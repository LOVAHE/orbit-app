use probe_core::frame::{parse_frames, FrameStream, RawFrame};
use probe_core::safety::clamp_interval_ms;
use probe_core::{DETECT_SCRIPT, SAMPLE_SCRIPT};
use russh::client::{self, Config, Handle, Handler, KeyboardInteractiveAuthResponse};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::client::AuthResult;
use russh::{ChannelMsg, MethodKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SshError {
    #[error("ssh transport error: {0}")]
    Transport(String),
    #[error("host key changed: expected {expected}, got {got}")]
    HostKeyChanged { expected: String, got: String },
    #[error("authentication failed for {user}@{host} ({why})")]
    AuthFailed { user: String, host: String, why: &'static str },
    #[error("key load error: {0}")]
    KeyLoad(String),
    #[error("frame timeout after {0}s")]
    FrameTimeout(u64),
    #[error("remote channel closed")]
    ChannelClosed,
    #[error("address is not public")]
    NotPublic,
    #[error("ssh transport error: {0}")]
    NotStarted(String),
}

static PUBLIC_ONLY: AtomicBool = AtomicBool::new(false);

pub fn public_only(on: bool) {
    PUBLIC_ONLY.store(on, Ordering::Relaxed);
}

fn public_v4(a: Ipv4Addr) -> bool {
    let o = a.octets();
    !(a.is_loopback()
        || a.is_private()
        || a.is_link_local()
        || a.is_unspecified()
        || a.is_broadcast()
        || a.is_multicast()
        || a.is_documentation()
        || o[0] == 0
        || o[0] >= 240
        || (o[0] == 100 && (o[1] & 0xc0) == 64)
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 198 && (o[1] & 0xfe) == 18))
}

fn public_v6(a: Ipv6Addr) -> bool {
    let s = a.segments();
    if let Some(v4) = a.to_ipv4_mapped() {
        return public_v4(v4);
    }
    if s[0] == 0x64 && s[1] == 0xff9b && s[2..6].iter().all(|x| *x == 0) {
        return public_v4(Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8));
    }
    if s[0] == 0x2002 {
        return public_v4(Ipv4Addr::new((s[1] >> 8) as u8, s[1] as u8, (s[2] >> 8) as u8, s[2] as u8));
    }
    !(a.is_loopback()
        || a.is_unspecified()
        || a.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00
        || (s[0] & 0xffc0) == 0xfe80
        || (s[0] == 0x2001 && s[1] == 0x0db8)
        || s[..6].iter().all(|x| *x == 0))
}

pub fn public_addr(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => public_v4(a),
        IpAddr::V6(a) => public_v6(a),
    }
}

#[derive(Clone)]
pub enum HostKeyPolicy {
    Pinned(String),
    Tofu(Arc<Mutex<Option<String>>>),
}

impl std::fmt::Debug for HostKeyPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pinned(fp) => write!(f, "Pinned({})", fp),
            Self::Tofu(_) => write!(f, "Tofu"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SshConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub key_path: Option<PathBuf>,
    pub key_pem: Option<String>,
    pub password: Option<String>,
    pub host_key_policy: HostKeyPolicy,
    pub keepalive_secs: u64,
}

struct ClientHandler {
    policy: HostKeyPolicy,
    seen_fingerprint: Arc<Mutex<Option<String>>>,
    mismatch: Arc<Mutex<Option<(String, String)>>>,
    matched: Arc<AtomicBool>,
    kex: Arc<Mutex<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Knock {
    SignedIn,
    Rejected,
    Reached,
    Out,
    KeyChanged,
}

pub fn knock_kind<T>(res: Option<&Result<T, SshError>>, reached: bool) -> Knock {
    match res {
        Some(Ok(_)) => Knock::SignedIn,
        Some(Err(SshError::HostKeyChanged { .. })) => Knock::KeyChanged,
        Some(Err(SshError::AuthFailed { .. })) if reached => Knock::Rejected,
        _ if reached => Knock::Reached,
        _ => Knock::Out,
    }
}

impl Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key: server_public_key, .. } = server_public_key else {
            return Ok(false);
        };
        let fp = server_public_key.fingerprint(HashAlg::Sha256).to_string();
        if let Ok(mut guard) = self.seen_fingerprint.lock() {
            *guard = Some(fp.clone());
        }
        match &self.policy {
            HostKeyPolicy::Pinned(expected) => {
                if expected == &fp {
                    self.matched.store(true, Ordering::SeqCst);
                    Ok(true)
                } else {
                    if let Ok(mut m) = self.mismatch.lock() {
                        *m = Some((expected.clone(), fp));
                    }
                    Ok(false)
                }
            }
            HostKeyPolicy::Tofu(slot) => {
                let mut guard = slot.lock().unwrap();
                match guard.as_deref() {
                    None => {
                        *guard = Some(fp);
                        Ok(true)
                    }
                    Some(expected) if expected == fp => Ok(true),
                    Some(expected) => {
                        if let Ok(mut m) = self.mismatch.lock() {
                            *m = Some((expected.to_string(), fp));
                        }
                        Ok(false)
                    }
                }
            }
        }
    }

    async fn kex_done(&mut self, _: Option<&[u8]>, names: &russh::Names, _: &mut client::Session) -> Result<(), Self::Error> {
        if let Ok(mut k) = self.kex.lock() {
            *k = names.kex.as_ref().to_string();
        }
        Ok(())
    }
}

const MAX_LINE_BYTES: usize = 1024 * 1024;
const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
const MAX_EXEC_BYTES: usize = 8 * 1024 * 1024;

pub struct SshSession {
    handle: Handle<ClientHandler>,
    pub fingerprint: String,
    pub latency_ms: u64,
    pub kex: String,
}

impl SshSession {
    pub async fn connect(cfg: &SshConfig) -> Result<Self, SshError> {
        Self::open(cfg, Arc::new(AtomicBool::new(false))).await
    }

    pub async fn knock(cfg: &SshConfig, secs: u64) -> (Knock, Option<Self>) {
        let matched = Arc::new(AtomicBool::new(false));
        let res = tokio::time::timeout(Duration::from_secs(secs), Self::open(cfg, matched.clone())).await;
        let reached = matched.load(Ordering::SeqCst);
        let kind = knock_kind(res.as_ref().ok(), reached);
        (kind, res.ok().and_then(Result::ok))
    }

    async fn open(cfg: &SshConfig, matched: Arc<AtomicBool>) -> Result<Self, SshError> {
        let key_pair = if let Some(ref pem) = cfg.key_pem {
            Some(russh::keys::decode_secret_key(pem, None).map_err(|e| SshError::KeyLoad(e.to_string()))?)
        } else if let Some(ref path) = cfg.key_path {
            Some(russh::keys::load_secret_key(path, None).map_err(|e| SshError::KeyLoad(e.to_string()))?)
        } else if cfg.password.as_deref().is_some_and(|p| !p.is_empty()) {
            None
        } else {
            return Err(SshError::KeyLoad("no private key or password provided".to_string()));
        };

        let mut ssh_cfg = Config::default();
        ssh_cfg.keepalive_interval = Some(Duration::from_secs(cfg.keepalive_secs.max(5)));
        ssh_cfg.keepalive_max = 4;
        ssh_cfg.preferred.kex = std::borrow::Cow::Owned(vec![
            russh::kex::MLKEM768X25519_SHA256,
            russh::kex::CURVE25519,
            russh::kex::CURVE25519_PRE_RFC_8731,
            russh::kex::DH_GEX_SHA256,
            russh::kex::DH_G18_SHA512,
            russh::kex::DH_G17_SHA512,
            russh::kex::DH_G16_SHA512,
            russh::kex::DH_G15_SHA512,
            russh::kex::DH_G14_SHA256,
            russh::kex::ECDH_SHA2_NISTP256,
            russh::kex::ECDH_SHA2_NISTP384,
            russh::kex::ECDH_SHA2_NISTP521,
            russh::kex::EXTENSION_SUPPORT_AS_CLIENT,
            russh::kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT,
        ]);
        ssh_cfg.preferred.mac = std::borrow::Cow::Owned(vec![
            russh::mac::HMAC_SHA512_ETM,
            russh::mac::HMAC_SHA256_ETM,
            russh::mac::HMAC_SHA512,
            russh::mac::HMAC_SHA256,
            russh::mac::HMAC_SHA1_ETM,
            russh::mac::HMAC_SHA1,
        ]);
        let ssh_cfg = Arc::new(ssh_cfg);

        let seen = Arc::new(Mutex::new(None));
        let mismatch = Arc::new(Mutex::new(None));
        let kex = Arc::new(Mutex::new(String::new()));
        let handler = ClientHandler {
            policy: cfg.host_key_policy.clone(),
            seen_fingerprint: seen.clone(),
            mismatch: mismatch.clone(),
            matched,
            kex: kex.clone(),
        };

        let t0 = Instant::now();
        let connect_res = if PUBLIC_ONLY.load(Ordering::Relaxed) {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((cfg.host.as_str(), cfg.port)).await.map_err(|e| SshError::Transport(e.to_string()))?.collect();
            let target = found.into_iter().find(|a| public_addr(a.ip())).ok_or(SshError::NotPublic)?;
            client::connect(ssh_cfg, target, handler).await
        } else {
            client::connect(ssh_cfg, format!("{}:{}", cfg.host, cfg.port), handler).await
        };
        if let Some((expected, got)) = mismatch.lock().unwrap().take() {
            return Err(SshError::HostKeyChanged { expected, got });
        }
        let mut handle = connect_res.map_err(|e| SshError::Transport(e.to_string()))?;
        let latency_ms = t0.elapsed().as_millis() as u64;

        let fail = |e: russh::Error| SshError::Transport(e.to_string());
        let mut why = "refused";
        let accepted = match key_pair {
            Some(key_pair) => {
                let best_hash = if key_pair.algorithm().is_rsa() {
                    handle.best_supported_rsa_hash().await.ok().flatten().flatten()
                } else {
                    None
                };
                handle
                    .authenticate_publickey(&cfg.user, PrivateKeyWithHashAlg::new(Arc::new(key_pair), best_hash))
                    .await
                    .map_err(fail)?
                    .success()
            }
            None => {
                let password = cfg.password.clone().unwrap_or_default();
                let offered = match handle.authenticate_none(&cfg.user).await.map_err(fail)? {
                    AuthResult::Success => None,
                    AuthResult::Failure { remaining_methods, .. } => Some(remaining_methods),
                };
                let has = |m: MethodKind| offered.as_ref().is_some_and(|set| set.is_empty() || set.contains(&m));
                let mut answered = false;
                let mut done = offered.is_none();
                let plain = |text: &str| text.to_ascii_lowercase().replace(&cfg.user.to_ascii_lowercase(), "<user>").replace(&cfg.host.to_ascii_lowercase(), "<host>");
                if !done && has(MethodKind::KeyboardInteractive) {
                    let mut reply = handle.authenticate_keyboard_interactive_start(&cfg.user, None::<String>).await.map_err(fail)?;
                    let mut rounds = 0;
                    done = loop {
                        match reply {
                            KeyboardInteractiveAuthResponse::Success => break true,
                            KeyboardInteractiveAuthResponse::InfoRequest { ref prompts, .. } if rounds < 4 => {
                                rounds += 1;
                                let lone = prompts.len() == 1 && !answered;
                                let wants_password = |p: &russh::client::Prompt| {
                                    let text = plain(&p.prompt);
                                    let code = ["code", "otp", "token", "verif", "factor"].iter().any(|w| text.contains(w));
                                    !p.echo && !code && (text.contains("assword") || lone)
                                };
                                if prompts.iter().any(|p| !wants_password(p)) || (answered && !prompts.is_empty()) {
                                    why = if answered && prompts.iter().all(wants_password) { "wrong_password" } else { "needs_code" };
                                    answered = true;
                                    break false;
                                }
                                answered |= !prompts.is_empty();
                                let answers = prompts.iter().map(|_| password.clone()).collect();
                                reply = handle.authenticate_keyboard_interactive_respond(answers).await.map_err(fail)?;
                            }
                            _ => {
                                if answered {
                                    why = "wrong_password";
                                }
                                break false;
                            }
                        }
                    };
                }
                if !done && !answered && has(MethodKind::Password) {
                    match handle.authenticate_password(&cfg.user, &password).await.map_err(fail)? {
                        AuthResult::Success => done = true,
                        AuthResult::Failure { partial_success: true, .. } => why = "needs_code",
                        AuthResult::Failure { .. } => why = "wrong_password",
                    }
                } else if !done && !has(MethodKind::KeyboardInteractive) && !has(MethodKind::Password) {
                    why = "password_off";
                }
                done
            }
        };

        if !accepted {
            return Err(SshError::AuthFailed {
                user: cfg.user.clone(),
                host: cfg.host.clone(),
                why,
            });
        }

        let fingerprint = seen.lock().unwrap().clone().unwrap_or_default();
        let kex = kex.lock().unwrap().clone();
        Ok(Self {
            handle,
            fingerprint,
            latency_ms,
            kex,
        })
    }

    pub async fn exec_script(&self, script: &str, timeout_secs: u64) -> Result<String, SshError> {
        let mut channel = self
            .handle
            .channel_open_session()
            .await
            .map_err(|e| SshError::Transport(e.to_string()))?;
        channel
            .exec(true, "sh -s")
            .await
            .map_err(|e| SshError::Transport(e.to_string()))?;
        channel
            .data(script.as_bytes())
            .await
            .map_err(|e| SshError::Transport(e.to_string()))?;
        channel
            .eof()
            .await
            .map_err(|e| SshError::Transport(e.to_string()))?;

        let mut out = Vec::new();
        let deadline = Duration::from_secs(timeout_secs.max(5));
        loop {
            let msg = tokio::time::timeout(deadline, channel.wait())
                .await
                .map_err(|_| SshError::FrameTimeout(timeout_secs))?;
            match msg {
                Some(ChannelMsg::Data { data }) => {
                    if out.len() + data.len() > MAX_EXEC_BYTES {
                        let _ = channel.close().await;
                        return Err(SshError::Transport("output exceeds size limit".to_string()));
                    }
                    out.extend_from_slice(&data);
                }
                Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => break,
                _ => {}
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    pub async fn run_detect(&self) -> Result<(String, RawFrame), SshError> {
        let raw = self.exec_script(DETECT_SCRIPT, 15).await?;
        let frames = parse_frames(&raw);
        let frame = frames
            .into_iter()
            .next()
            .ok_or_else(|| SshError::Transport("empty detect output".to_string()))?;
        Ok((raw, frame))
    }

    pub async fn stream_samples<F>(
        &self,
        interval_ms: u64,
        once: bool,
        mut on_frame: F,
    ) -> Result<(), SshError>
    where
        F: FnMut(String, RawFrame) -> bool,
    {
        let interval = clamp_interval_ms(interval_ms);
        let cmd = format!("sh -s -- {} {}", interval, if once { 1 } else { 0 });

        let mut channel = self
            .handle
            .channel_open_session()
            .await
            .map_err(|e| SshError::Transport(e.to_string()))?;
        channel
            .exec(true, cmd)
            .await
            .map_err(|e| SshError::Transport(e.to_string()))?;
        channel
            .data(SAMPLE_SCRIPT.as_bytes())
            .await
            .map_err(|e| SshError::Transport(e.to_string()))?;
        channel
            .eof()
            .await
            .map_err(|e| SshError::Transport(e.to_string()))?;

        let timeout = Duration::from_millis((interval * 3).max(10_000));
        let mut parser = FrameStream::new();
        let mut buf: Vec<u8> = Vec::new();
        let mut frame_raw = String::new();

        loop {
            let msg = tokio::time::timeout(timeout, channel.wait())
                .await
                .map_err(|_| SshError::FrameTimeout((interval * 3).max(10_000) / 1000))?;
            match msg {
                Some(ChannelMsg::Data { data }) => {
                    buf.extend_from_slice(&data);
                    let mut start = 0;
                    while let Some(nl) = buf[start..].iter().position(|&b| b == b'\n') {
                        let end = start + nl + 1;
                        let line = String::from_utf8_lossy(&buf[start..end]).into_owned();
                        start = end;
                        if frame_raw.len() + line.len() > MAX_FRAME_BYTES {
                            let _ = channel.close().await;
                            return Err(SshError::Transport("frame exceeds size limit".to_string()));
                        }
                        frame_raw.push_str(&line);
                        if let Some(frame) = parser.push_line(&line) {
                            let raw_copy = std::mem::take(&mut frame_raw);
                            if !on_frame(raw_copy, frame) {
                                let _ = channel.close().await;
                                return Ok(());
                            }
                        }
                    }
                    buf.drain(..start);
                    if buf.len() > MAX_LINE_BYTES {
                        let _ = channel.close().await;
                        return Err(SshError::Transport("line exceeds size limit".to_string()));
                    }
                }
                Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => break,
                _ => {}
            }
        }
        Ok(())
    }

    pub async fn close(self) -> Result<(), SshError> {
        self.handle
            .disconnect(russh::Disconnect::ByApplication, "", "en")
            .await
            .map_err(|e| SshError::Transport(e.to_string()))
    }
}

pub enum TermEvent {
    Data(Vec<u8>),
    Exit(u32),
    Closed,
}

pub struct Terminal {
    channel: russh::Channel<russh::client::Msg>,
}

impl Terminal {
    pub async fn next(&mut self) -> TermEvent {
        loop {
            match self.channel.wait().await {
                Some(ChannelMsg::Data { data }) => return TermEvent::Data(data.to_vec()),
                Some(ChannelMsg::ExtendedData { data, .. }) => return TermEvent::Data(data.to_vec()),
                Some(ChannelMsg::ExitStatus { exit_status }) => return TermEvent::Exit(exit_status),
                Some(ChannelMsg::Close) | None => return TermEvent::Closed,
                _ => continue,
            }
        }
    }

    pub async fn write(&self, bytes: &[u8]) -> Result<(), SshError> {
        self.channel.data(bytes).await.map_err(|e| SshError::Transport(e.to_string()))
    }

    pub async fn resize(&self, cols: u32, rows: u32) -> Result<(), SshError> {
        self.channel.window_change(cols, rows, 0, 0).await.map_err(|e| SshError::Transport(e.to_string()))
    }

    pub async fn close(&self) {
        let _ = self.channel.close().await;
    }
}

pub enum DuplexEvent {
    Data(Vec<u8>),
    Closed(Option<u32>),
    TooBig,
}

pub struct Duplex {
    reader: russh::ChannelReadHalf,
    writer: russh::ChannelWriteHalf<russh::client::Msg>,
    open: bool,
    total: usize,
    max: usize,
    status: Option<u32>,
}

impl Duplex {
    pub async fn next(&mut self) -> DuplexEvent {
        loop {
            match self.reader.wait().await {
                Some(ChannelMsg::Data { data }) => {
                    self.total += data.len();
                    if self.total > self.max {
                        return DuplexEvent::TooBig;
                    }
                    return DuplexEvent::Data(data.to_vec());
                }
                Some(ChannelMsg::ExitStatus { exit_status }) => self.status = Some(exit_status),
                Some(ChannelMsg::Close) | None => return DuplexEvent::Closed(self.status),
                _ => {}
            }
        }
    }

    pub async fn write(&self, bytes: &[u8]) -> Result<(), SshError> {
        if !self.open {
            return Err(SshError::Transport("stdin is closed".to_string()));
        }
        self.writer.data(bytes).await.map_err(|e| SshError::Transport(e.to_string()))
    }

    pub async fn close_stdin(&mut self) {
        if std::mem::replace(&mut self.open, false) {
            let _ = self.writer.eof().await;
        }
    }

    pub fn stdin_open(&self) -> bool {
        self.open
    }

    pub async fn close(&mut self) {
        self.open = false;
        let _ = self.writer.close().await;
    }
}

impl SshSession {
    pub async fn ping(&self) -> Result<f64, SshError> {
        let started = Instant::now();
        let channel = tokio::time::timeout(Duration::from_secs(10), self.handle.channel_open_session())
            .await
            .map_err(|_| SshError::FrameTimeout(10))?
            .map_err(|e| SshError::Transport(e.to_string()))?;
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        let _ = channel.close().await;
        Ok(ms)
    }

    pub async fn exec_raw(&self, command: &str, stdin: &[u8], max: usize, timeout_secs: u64) -> Result<(Vec<u8>, Option<u32>), SshError> {
        let mut out = Vec::new();
        let status = self.exec_stream(command, stdin, max, timeout_secs, |data| out.extend_from_slice(data)).await?;
        Ok((out, status))
    }

    pub async fn exec_stream(&self, command: &str, stdin: &[u8], max: usize, timeout_secs: u64, mut on_data: impl FnMut(&[u8])) -> Result<Option<u32>, SshError> {
        let fail = |e: russh::Error| SshError::Transport(e.to_string());
        let unstarted = |e: russh::Error| SshError::NotStarted(e.to_string());
        let channel = self.handle.channel_open_session().await.map_err(unstarted)?;
        channel.exec(true, shell_neutral(command).as_bytes()).await.map_err(unstarted)?;
        let (mut reader, writer) = channel.split();
        let send = async {
            writer.data(stdin).await.map_err(fail)?;
            writer.eof().await.map_err(fail)
        };
        let receive = async {
            let mut total = 0usize;
            let mut status = None;
            let deadline = Duration::from_secs(timeout_secs.max(5));
            loop {
                let msg = tokio::time::timeout(deadline, reader.wait()).await.map_err(|_| SshError::FrameTimeout(timeout_secs))?;
                match msg {
                    Some(ChannelMsg::Data { data }) => {
                        total += data.len();
                        if total > max {
                            return Err(SshError::Transport("output exceeds size limit".to_string()));
                        }
                        on_data(&data);
                    }
                    Some(ChannelMsg::ExitStatus { exit_status }) => status = Some(exit_status),
                    Some(ChannelMsg::Close) | None => break,
                    _ => {}
                }
            }
            Ok(status)
        };
        let (sent, received) = tokio::join!(send, receive);
        let _ = writer.close().await;
        sent?;
        received
    }

    pub async fn exec_duplex(&self, command: &str, max: usize) -> Result<Duplex, SshError> {
        let fail = |e: russh::Error| SshError::Transport(e.to_string());
        let channel = self.handle.channel_open_session().await.map_err(fail)?;
        channel.exec(true, shell_neutral(command).as_bytes()).await.map_err(fail)?;
        let (reader, writer) = channel.split();
        Ok(Duplex { reader, writer, open: true, total: 0, max, status: None })
    }

    pub async fn open_terminal(&self, cols: u32, rows: u32, command: Option<&str>) -> Result<Terminal, SshError> {
        let fail = |e: russh::Error| SshError::Transport(e.to_string());
        let channel = self.handle.channel_open_session().await.map_err(fail)?;
        channel.request_pty(false, "xterm-256color", cols.clamp(20, 500), rows.clamp(5, 300), 0, 0, &[]).await.map_err(fail)?;
        match command {
            Some(c) => channel.exec(false, c).await.map_err(fail)?,
            None => channel.request_shell(false).await.map_err(fail)?,
        }
        Ok(Terminal { channel })
    }
}

pub fn shell_neutral(command: &str) -> String {
    if !command.contains(['\n', '\\', '!']) {
        return command.to_string();
    }
    let mut out = String::from("sh -c 'eval \"$(printf %b \"");
    for b in command.bytes() {
        if b.is_ascii_alphanumeric() || b" ,._+:@%/=-".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("\\0{:03o}", b));
        }
    }
    out.push_str("\")\"'");
    out
}

#[cfg(test)]
mod public_tests {
    use super::{public_addr, public_only, HostKeyPolicy, Knock, SshConfig, SshError, SshSession};
    use std::sync::{Arc, Mutex};

    #[test]
    fn only_public_addresses_pass() {
        for a in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "172.31.255.254", "192.168.1.1", "169.254.169.254", "100.64.0.1", "100.127.255.255", "0.0.0.0", "0.1.2.3", "255.255.255.255", "224.0.0.1", "240.0.0.1", "192.0.0.8", "192.0.2.1", "198.51.100.7", "203.0.113.9", "198.18.0.1", "198.19.255.255", "::1", "::", "fc00::1", "fd12:3456::1", "fe80::1", "ff02::1", "2001:db8::1", "::ffff:127.0.0.1", "::ffff:10.0.0.1", "64:ff9b::a00:1", "2002:7f00:1::1", "::7f00:1"] {
            assert!(!public_addr(a.parse().unwrap()), "{a}");
        }
        for a in ["1.1.1.1", "8.8.8.8", "100.63.255.255", "100.128.0.1", "172.15.0.1", "172.32.0.1", "198.17.255.255", "198.20.0.1", "192.0.1.1", "2606:4700:4700::1111", "2a01:4f8::1", "::ffff:8.8.8.8", "64:ff9b::808:808", "2002:808:808::1"] {
            assert!(public_addr(a.parse().unwrap()), "{a}");
        }
    }

    #[test]
    fn only_a_refused_sign_in_counts_as_rejected() {
        use super::knock_kind;
        let auth: Result<(), SshError> = Err(SshError::AuthFailed { user: "u".into(), host: "h".into(), why: "key_refused" });
        let transport: Result<(), SshError> = Err(SshError::Transport("reset".into()));
        let changed: Result<(), SshError> = Err(SshError::HostKeyChanged { expected: "a".into(), got: "b".into() });
        assert_eq!(knock_kind(Some(&Ok(())), true), Knock::SignedIn);
        assert_eq!(knock_kind(Some(&auth), true), Knock::Rejected);
        assert_eq!(knock_kind(Some(&transport), true), Knock::Reached);
        assert_eq!(knock_kind::<()>(None, true), Knock::Reached);
        assert_eq!(knock_kind(Some(&transport), false), Knock::Out);
        assert_eq!(knock_kind::<()>(None, false), Knock::Out);
        assert_eq!(knock_kind(Some(&auth), false), Knock::Out);
        assert_eq!(knock_kind(Some(&changed), true), Knock::KeyChanged);
    }

    #[tokio::test]
    async fn a_local_target_is_refused_before_any_connection() {
        public_only(true);
        for host in ["127.0.0.1", "localhost", "10.0.0.5", "::1", "169.254.169.254"] {
            let cfg = SshConfig { host: host.into(), port: 22, user: "u".into(), key_path: None, key_pem: None, password: Some("x".into()), host_key_policy: HostKeyPolicy::Tofu(Arc::new(Mutex::new(None))), keepalive_secs: 30 };
            assert!(matches!(SshSession::connect(&cfg).await, Err(SshError::NotPublic)), "{host}");
            assert!(matches!(SshSession::knock(&cfg, 5).await, (Knock::Out, None)), "{host}");
        }
        public_only(false);
    }
}

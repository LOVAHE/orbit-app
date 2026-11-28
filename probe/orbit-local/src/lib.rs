mod blob;
pub mod ffi;
mod ui;
mod vault;
mod web;

use base64::Engine;
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Config {
    pub data_dir: PathBuf,
    pub data_key: [u8; 32],
    pub token: String,
    pub ui_dir: Option<PathBuf>,
    pub version: String,
    pub platform: String,
}

#[derive(Deserialize)]
struct RawConfig {
    data_dir: String,
    data_key: String,
    token: String,
    ui_dir: Option<String>,
    version: Option<String>,
    platform: Option<String>,
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let raw: RawConfig = serde_json::from_str(text).map_err(|_| "the configuration is not the expected JSON object".to_string())?;
        let data_key: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(raw.data_key.trim()).ok().and_then(|k| k.try_into().ok()).ok_or("data_key is not 32 bytes of base64")?;
        let token_ok = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(raw.token.trim_end_matches('=')).is_ok_and(|t| t.len() == 32);
        if !token_ok || raw.token.contains('=') {
            return Err("token is not 32 bytes of unpadded base64url".into());
        }
        if raw.data_dir.trim().is_empty() {
            return Err("data_dir is empty".into());
        }
        let platform = raw.platform.unwrap_or_default();
        if !matches!(platform.as_str(), "ios" | "android" | "macos" | "windows" | "linux") {
            return Err("platform is not one of ios, android, macos, windows".into());
        }
        Ok(Config {
            data_dir: PathBuf::from(raw.data_dir),
            data_key,
            token: raw.token,
            ui_dir: raw.ui_dir.filter(|d| !d.trim().is_empty()).map(PathBuf::from),
            version: raw.version.unwrap_or_default().chars().filter(|c| !c.is_control()).take(40).collect(),
            platform,
        })
    }
}

struct Running {
    rt: tokio::runtime::Runtime,
    port: u16,
    app: axum::Router,
    server: tokio::task::JoinHandle<()>,
    proof: String,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

fn running() -> std::sync::MutexGuard<'static, Option<Running>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

fn serve(rt: &tokio::runtime::Runtime, listener: std::net::TcpListener, app: axum::Router) -> Result<tokio::task::JoinHandle<()>, String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let _in = rt.enter();
    let listener = tokio::net::TcpListener::from_std(listener).map_err(|e| e.to_string())?;
    Ok(rt.spawn(async move {
        let _ = axum::serve(listener, app.into_make_service()).await;
    }))
}

fn bind(dir: &std::path::Path) -> std::io::Result<std::net::TcpListener> {
    let file = dir.join("port");
    let kept = std::fs::read_to_string(&file).ok().and_then(|t| t.trim().parse::<u16>().ok()).filter(|p| *p >= 1024);
    if let Some(listener) = kept.and_then(|p| std::net::TcpListener::bind(("127.0.0.1", p)).ok()) {
        return Ok(listener);
    }
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    let _ = std::fs::write(&file, listener.local_addr()?.port().to_string());
    Ok(listener)
}

pub fn start(config: Config) -> Result<u16, String> {
    let mut slot = running();
    if slot.is_some() {
        return Err("already started".into());
    }
    if config.ui_dir.is_none() && !ui::present() {
        return Err("ui_dir is missing and the page is not built into this library".into());
    }
    if let Some(dir) = &config.ui_dir {
        if !dir.join("app/index.html").is_file() {
            return Err("ui_dir has no app/index.html".into());
        }
    }
    orbit_serve::durable::private_dir(&config.data_dir).map_err(|e| format!("data_dir: {e}"))?;
    let store = vault::Store::new(&config.data_dir, config.data_key);
    let vault = store.load()?;
    let versions_dir = config.data_dir.join("versions");
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).thread_name("orbit-local").enable_all().build().map_err(|e| e.to_string())?;
    let listener = bind(&config.data_dir).map_err(|e| format!("bind: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    probe_ssh::public_only(false);
    let local = Arc::new(web::Local::new(config.token, port, vault.gen));
    let proof = orbit_serve::token(32);
    let serve_app = Arc::new(orbit_serve::App::new(local.clone(), orbit_serve::versions::Store::new(versions_dir, None)));
    let core = Arc::new(web::Core {
        serve: serve_app,
        local,
        entered: AtomicBool::new(false),
        proof: proof.clone(),
        seed: web::seed_of(&config.data_key),
        store,
        vault: tokio::sync::Mutex::new(vault),
        blobs: Mutex::new(blob::Blobs::new(blob::TTL, blob::MAX_HELD)),
        version: config.version,
        platform: config.platform,
        ui: config.ui_dir,
    });
    let sweeper = core.clone();
    rt.spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(30)).await;
            sweeper.blobs.lock().unwrap_or_else(|e| e.into_inner()).sweep();
        }
    });
    let app = web::router(core);
    let server = serve(&rt, listener, app.clone())?;
    *slot = Some(Running { rt, port, app, server, proof });
    Ok(port)
}

pub fn stop() {
    let Some(r) = running().take() else { return };
    r.server.abort();
    if tokio::runtime::Handle::try_current().is_ok() {
        r.rt.shutdown_background();
    } else {
        r.rt.shutdown_timeout(Duration::from_secs(2));
    }
}

fn answers(port: u16, proof: &str) -> bool {
    use std::io::{Read, Write};
    let Ok(mut stream) = std::net::TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(300)) else { return false };
    let wait = Some(Duration::from_millis(700));
    if stream.set_read_timeout(wait).is_err() || stream.set_write_timeout(wait).is_err() {
        return false;
    }
    let challenge = orbit_serve::token(24);
    let ask = format!("GET /alive/{challenge} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(ask.as_bytes()).is_err() {
        return false;
    }
    let mut reply = Vec::new();
    let _ = stream.take(4096).read_to_end(&mut reply);
    let expected = web::prove(proof, &challenge);
    reply.starts_with(b"HTTP/1.1 200") && reply.ends_with(expected.as_bytes())
}

pub fn resume() -> Result<u16, String> {
    let mut slot = running();
    let r = slot.as_mut().ok_or("not started")?;
    if !r.server.is_finished() && answers(r.port, &r.proof) {
        return Ok(r.port);
    }
    r.server.abort();
    if tokio::runtime::Handle::try_current().is_err() {
        let _ = r.rt.block_on(&mut r.server);
    }
    let listener = std::net::TcpListener::bind(("127.0.0.1", r.port)).map_err(|e| format!("bind: {e}"))?;
    r.server = serve(&r.rt, listener, r.app.clone())?;
    Ok(r.port)
}

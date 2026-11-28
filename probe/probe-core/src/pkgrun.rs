use crate::safety::shq;
use serde::Serialize;

pub const FILE_MAX: u64 = 1024 * 1024;
pub const TAIL: u64 = 64 * 1024;
pub const CHUNK: u64 = 64 * 1024;
pub const POLL_MS: u64 = 1000;
pub const STALE_MIN: u32 = 1;
const HEAD: &str = "@@orbit-pkg ";
const CMD: &str = "@@orbit-cmd ";
const END: &str = "@@orbit-end ";
const CUT: &str = "@@orbit-cut";
const META: &str = "@@pkg ";

const FILE: &str = r#"f="${TMPDIR:-/tmp}/.orbit-pkg-$(id -u)"
"#;

const IDENT: &str = r#"ident() { if [ -r "/proc/$1/stat" ]; then printf '%s-%s' "$(cat /proc/sys/kernel/random/boot_id 2>/dev/null)" "$(awk '{ sub(/^.*\) /, ""); print $20 }' "/proc/$1/stat" 2>/dev/null)"; else ps -o lstart= -p "$1" 2>/dev/null | tr -s ' ' '-'; fi; }
"#;

const STATE: &str = r#"state() {
  [ -f "$f" ] && [ ! -L "$f" ] && [ -O "$f" ] || { echo none; return; }
  tail -n 1 "$f" 2>/dev/null | grep -q '^@@orbit-end ' && { echo ended; return; }
  set -- $(head -n 1 "$f" 2>/dev/null)
  if [ "$1" != @@orbit-pkg ]; then
    [ -n "$(find "$f" -prune -mmin +STALE 2>/dev/null)" ] && echo dead || echo run
    return
  fi
  [ -n "$4" ] && [ "$(ident "$2")" = "$4" ] && { echo run; return; }
  tail -n 1 "$f" 2>/dev/null | grep -q '^@@orbit-end ' && echo ended || echo dead
}
"#;

const RUNNER: &str = r#"f=$1 n=$2 c=$3 a=$4
trap '' HUP
trap : TERM INT
g=$(awk '{ sub(/^.*\) /, ""); print $3 }' /proc/$$/stat 2>/dev/null)
[ -n "$g" ] || g=$(ps -o pgid= -p $$ 2>/dev/null | tr -d ' ')
printf '@@orbit-pkg %s %s %s\n@@orbit-cmd %s\n' $$ "${g:-0}" "$(ident $$)" "$(printf %s "$c" | tr '\n' ' ')" >> "$f"
{ trap : TERM INT; ( trap 'exit 143' TERM; trap 'exit 130' INT; eval "$c" ); printf '\n@@orbit-end-%s %s\n' "$n" "$?"; } </dev/null 2>&1 | ( trap '' TERM INT HUP; LC_ALL=C exec sh -c "$a" orbit-pkg "$n" MAX ) >> "$f"
"#;

const FILTER: &str = r#"n=$1 max=$2 b=0 cut=0 e=0 done=0 m="@@orbit-end-$1 "
put() { b=$((b + ${#1} + 1)); if [ "$b" -le "$max" ]; then printf '%s\n' "$1"; elif [ "$cut" = 0 ]; then cut=1; echo @@orbit-cut; fi; }
while IFS= read -r l || [ -n "$l" ]; do
  [ "$done" = 1 ] && continue
  case "$l" in
    "$m"*) while [ "$e" -gt 1 ]; do put ""; e=$((e - 1)); done; printf '@@orbit-end %s\n' "${l#"$m"}"; done=1; continue ;;
  esac
  if [ -z "$l" ]; then e=$((e + 1)); continue; fi
  while [ "$e" -gt 0 ]; do put ""; e=$((e - 1)); done
  case "$l" in @@orbit*) l=" $l" ;; esac
  put "$l"
done
"#;


pub fn start_script(command: &str) -> String {
    let runner = format!("{IDENT}{}", RUNNER.replace("MAX", &FILE_MAX.to_string()));
    format!(
        "{FILE}{IDENT}{FOREIGN}{state}case \"$(state)\" in run) echo busy; exit 0 ;; ended|dead) rm -f \"$f\" ;; esac\nif t=$(mktemp \"$f.XXXXXX\" 2>/dev/null); then ln \"$t\" \"$f\" 2>/dev/null; k=$?; rm -f \"$t\"; else ( umask 077; set -C; : > \"$f\" ) 2>/dev/null; k=$?; fi\n[ \"$k\" = 0 ] || {{ {FOREIGN}echo busy; exit 0; }}\nn=$(od -An -N8 -tx1 /dev/urandom 2>/dev/null | tr -d ' \\n')\n[ -n \"$n\" ] || n=$$$(date +%s)\nr={}\na={}\nc={}\nif command -v setsid >/dev/null 2>&1; then setsid sh -c \"$r\" orbit-pkg \"$f\" \"$n\" \"$c\" \"$a\" </dev/null >/dev/null 2>&1 & else sh -c \"$r\" orbit-pkg \"$f\" \"$n\" \"$c\" \"$a\" </dev/null >/dev/null 2>&1 & fi\necho started\n",
        shq(&runner),
        shq(FILTER),
        shq(command),
        state = STATE.replace("STALE", &STALE_MIN.to_string()),
    )
}

const FOREIGN: &str = r#"if [ -e "$f" ] || [ -L "$f" ]; then [ -f "$f" ] && [ ! -L "$f" ] && [ -O "$f" ] || { echo foreign; exit 0; }; fi; "#;

pub fn poll_script(from: Option<u64>) -> String {
    let from = match from {
        Some(n) => n.to_string(),
        None => "tail".to_string(),
    };
    format!(
        "{FILE}{IDENT}{state}s=$(state)\nz=0\n[ \"$s\" = none ] || z=$(wc -c < \"$f\" | tr -d ' ')\no={from}\n[ \"$o\" = tail ] && {{ o=$((z - {TAIL})); [ \"$o\" -lt 0 ] && o=0; }}\n[ \"$o\" -gt \"$z\" ] && o=$z\nprintf '{META}%s %s %s\\n' \"$s\" \"$z\" \"$o\"\n[ \"$s\" = none ] && exit 0\nhead -n 2 \"$f\" 2>/dev/null | grep -e '^{HEAD}' -e '^{CMD}'\necho @@data\n[ \"$o\" -lt \"$z\" ] && tail -c +$((o + 1)) \"$f\" 2>/dev/null | head -c $(( z - o < {CHUNK} ? z - o : {CHUNK} ))\nexit 0\n",
        state = STATE.replace("STALE", &STALE_MIN.to_string()),
        HEAD = HEAD.trim_end(),
        CMD = CMD.trim_end(),
    )
}

pub fn clean_script() -> String {
    format!("{FILE}{IDENT}{state}case \"$(state)\" in ended|dead) rm -f \"$f\" ;; esac\nexit 0\n", state = STATE.replace("STALE", &STALE_MIN.to_string()))
}

pub fn stop_command(group: u32) -> Option<String> {
    (group > 1).then(|| format!("kill -s TERM -- -{group}"))
}

pub fn stop_script(head: &Head) -> Option<String> {
    let cmd = stop_command(head.group)?;
    if head.pid <= 1 || !ident_ok(&head.ident) {
        return None;
    }
    Some(format!(
        "{FILE}{IDENT}set -- $(head -n 1 \"$f\" 2>/dev/null)\n[ -O \"$f\" ] && [ \"$2\" = {pid} ] && [ \"$3\" = {group} ] && [ \"$4\" = {ident} ] && [ \"$(ident {pid})\" = {ident} ] || {{ echo gone; exit 0; }}\n{cmd} 2>/dev/null || kill -s TERM -{group} 2>/dev/null\necho stopped\n",
        pid = head.pid,
        group = head.group,
        ident = shq(&head.ident),
    ))
}

fn ident_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b':'))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Live {
    None,
    Run,
    Ended,
    Dead,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Head {
    pub pid: u32,
    pub group: u32,
    pub ident: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Poll {
    pub live: Live,
    pub size: u64,
    pub from: u64,
    pub head: Option<Head>,
    pub command: String,
    pub data: Vec<u8>,
}

pub fn parse_poll(out: &[u8]) -> Option<Poll> {
    let nl = out.iter().position(|b| *b == b'\n')?;
    let meta = std::str::from_utf8(&out[..nl]).ok()?.strip_prefix(META)?;
    let mut w = meta.split_whitespace();
    let live = match w.next()? {
        "none" => Live::None,
        "run" => Live::Run,
        "ended" => Live::Ended,
        "dead" => Live::Dead,
        _ => return None,
    };
    let size = w.next()?.parse().ok()?;
    let from = w.next()?.parse().ok()?;
    let mut poll = Poll { live, size, from, head: None, command: String::new(), data: Vec::new() };
    if live == Live::None {
        return Some(poll);
    }
    let mut rest = &out[nl + 1..];
    loop {
        let nl = rest.iter().position(|b| *b == b'\n')?;
        let line = String::from_utf8_lossy(&rest[..nl]).to_string();
        rest = &rest[nl + 1..];
        if line == "@@data" {
            break;
        }
        if let Some(h) = line.strip_prefix(HEAD) {
            let mut w = h.split_whitespace();
            let pid = w.next().and_then(|v| v.parse().ok());
            let group = w.next().and_then(|v| v.parse().ok());
            let ident = w.next().unwrap_or("").to_string();
            if let (Some(pid), Some(group)) = (pid, group) {
                poll.head = Some(Head { pid, group, ident });
            }
        } else if let Some(c) = line.strip_prefix(CMD) {
            poll.command = c.to_string();
        }
    }
    poll.data = rest.to_vec();
    Some(poll)
}

#[derive(Debug, Default)]
pub struct Follow {
    pub offset: u64,
    started: bool,
    skip: bool,
    carry: Vec<u8>,
    pub code: Option<u32>,
    pub cut: bool,
    pub ended: bool,
}

impl Follow {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn moved(&self, poll: &Poll) -> bool {
        self.started && (poll.size < self.offset || poll.from != self.offset)
    }

    pub fn feed(&mut self, poll: &Poll) -> String {
        if !self.started {
            self.started = true;
            self.offset = poll.from;
            self.skip = poll.from > 0;
        }
        if poll.from != self.offset {
            return String::new();
        }
        self.offset += poll.data.len() as u64;
        let mut bytes = std::mem::take(&mut self.carry);
        bytes.extend_from_slice(&poll.data);
        if self.skip {
            match bytes.iter().position(|b| *b == b'\n') {
                Some(nl) => {
                    bytes.drain(..=nl);
                    self.skip = false;
                }
                None => return String::new(),
            }
        }
        let mut text = String::new();
        for line in bytes.split_inclusive(|b| *b == b'\n') {
            if !line.ends_with(b"\n") {
                self.carry = line.to_vec();
                break;
            }
            let body = String::from_utf8_lossy(&line[..line.len() - 1]);
            if body.starts_with(HEAD) || body.starts_with(CMD) {
                continue;
            }
            if let Some(code) = body.strip_prefix(END) {
                self.ended = true;
                self.code = code.trim().parse().ok();
                continue;
            }
            if body == CUT {
                self.cut = true;
                continue;
            }
            match body.strip_prefix(' ').filter(|r| r.starts_with("@@orbit")) {
                Some(r) => text.push_str(r),
                None => text.push_str(&body),
            }
            text.push('\n');
        }
        text
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PkgEnd {
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    pub truncated: bool,
}

pub fn end_of(live: Live, follow: &Follow) -> Option<PkgEnd> {
    match live {
        Live::Ended => Some(match follow.code {
            Some(c) if c == 128 + 15 || c == 128 + 2 => PkgEnd { state: "stopped", code: None, reason: None, truncated: follow.cut },
            Some(c) => PkgEnd { state: "done", code: Some(c), reason: None, truncated: follow.cut },
            None => PkgEnd { state: "failed", code: None, reason: Some("signal"), truncated: follow.cut },
        }),
        Live::Dead => Some(PkgEnd { state: "failed", code: None, reason: Some("pkg_lost"), truncated: follow.cut }),
        _ => None,
    }
}

const KEEP: &str = r#"C=/proc/self/cgroup
L=/org/freedesktop/login1
printf 'user %s\n' "$(id -un 2>/dev/null)"
grep -q '/session-[^/]*\.scope$' "$C" 2>/dev/null || { echo free; exit 0; }
echo scope
if command -v busctl >/dev/null 2>&1 && busctl get-property org.freedesktop.login1 $L org.freedesktop.login1.Manager KillUserProcesses >/dev/null 2>&1; then
  for p in KillUserProcesses KillExcludeUsers KillOnlyUsers; do printf 'bus %s %s\n' "$p" "$(busctl get-property org.freedesktop.login1 $L org.freedesktop.login1.Manager "$p" 2>/dev/null)"; done
else
  for x in /usr/lib/systemd/logind.conf /etc/systemd/logind.conf /usr/lib/systemd/logind.conf.d/*.conf /run/systemd/logind.conf.d/*.conf /etc/systemd/logind.conf.d/*.conf; do
    [ -f "$x" ] && sed -n 's/^[[:space:]]*\(Kill[A-Za-z]*\)[[:space:]]*=[[:space:]]*/conf \1 /p' "$x" 2>/dev/null
  done
fi
exit 0
"#;

pub fn keep_script() -> String {
    KEEP.to_string()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Logind {
    pub user: String,
    pub scope: bool,
    pub kill: bool,
    pub exclude: Vec<String>,
    pub only: Vec<String>,
}

fn names(text: &str) -> Vec<String> {
    text.split_whitespace().map(|w| w.trim_matches('"').to_string()).filter(|w| !w.is_empty()).collect()
}

fn yes(text: &str) -> bool {
    matches!(text.trim().trim_matches('"').to_ascii_lowercase().as_str(), "true" | "yes" | "1" | "on" | "y" | "t")
}

pub fn parse_logind(text: &str) -> Logind {
    let mut l = Logind::default();
    for line in text.lines() {
        let (head, rest) = line.split_once(' ').unwrap_or((line, ""));
        match head {
            "user" => l.user = rest.trim().to_string(),
            "scope" => l.scope = true,
            "bus" | "conf" => {
                let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
                let value = if head == "bus" { value.trim().split_once(' ').map_or("", |(_, v)| v) } else { value.trim() };
                match key {
                    "KillUserProcesses" => l.kill = yes(value),
                    "KillExcludeUsers" | "KillOnlyUsers" => {
                        let list = if head == "bus" { names(value.split_once(' ').map_or("", |(_, v)| v)) } else { names(value) };
                        if key == "KillExcludeUsers" {
                            l.exclude = list;
                        } else {
                            l.only = list;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    l
}

pub fn survives(l: &Logind) -> bool {
    if !l.scope {
        return true;
    }
    let excluded = if l.exclude.is_empty() { l.user == "root" } else { l.exclude.iter().any(|u| *u == l.user) };
    if excluded {
        return true;
    }
    if !l.only.is_empty() {
        return !l.only.iter().any(|u| *u == l.user);
    }
    !l.kill
}

pub const RECENT_SECS: u64 = 600;
pub const RECENT_MAX: usize = 512;

#[derive(Debug, Default)]
pub struct Recent {
    ends: std::collections::HashMap<String, (std::time::Instant, String, PkgEnd)>,
}

impl Recent {
    pub fn new() -> Self {
        Self::default()
    }

    fn prune(&mut self, now: std::time::Instant) {
        self.ends.retain(|_, (at, _, _)| now.saturating_duration_since(*at).as_secs() < RECENT_SECS);
        while self.ends.len() >= RECENT_MAX {
            let Some(old) = self.ends.iter().min_by_key(|(_, (at, _, _))| *at).map(|(k, _)| k.clone()) else { break };
            self.ends.remove(&old);
        }
    }

    pub fn put(&mut self, key: &str, ident: &str, end: PkgEnd, now: std::time::Instant) {
        if ident.is_empty() {
            return;
        }
        self.prune(now);
        self.ends.insert(key.to_string(), (now, ident.to_string(), end));
    }

    pub fn get(&self, key: &str, ident: &str, now: std::time::Instant) -> Option<PkgEnd> {
        self.ends.get(key).filter(|(at, id, _)| !ident.is_empty() && id == ident && now.saturating_duration_since(*at).as_secs() < RECENT_SECS).map(|(_, _, end)| end.clone())
    }

    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }
}

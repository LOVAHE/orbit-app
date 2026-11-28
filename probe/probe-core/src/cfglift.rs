use crate::actions::shown;
use crate::safety::sudo_n;
use crate::edit::{eol_of, tmp_path, EditTarget};
use crate::parsers::tools::{content_hash, normalize_path, parse_list, ConfigTree, ListedFile, CONFIG_LIST_MAX, CONFIG_MAX_BYTES};

pub const PRELUDE_SCRIPT: &str = r#"u=$(id -u 2>/dev/null)
s=f
stat -c %s / >/dev/null 2>&1 && s=c
printf '@@lift %s %s %s\n' "${u:-x}" "$s" "$HOME"
[ "$u" = 0 ] && shift 2
{ e=$({ "$@" 1>&3 3>&-; } 2>&1); r=$?; } 3>&1
[ "$r" = 0 ] || printf '%s\n' "$e"
exit "$r"
"#;

pub const PRELUDE_ROOT_SCRIPT: &str = r#"u=$(id -u 2>/dev/null)
s=f
stat -c %s / >/dev/null 2>&1 && s=c
printf '@@lift %s %s %s\n' "${u:-x}" "$s" "$HOME"
[ "$u" = 0 ] || exit 0
{ e=$({ "$@" 1>&3 3>&-; } 2>&1); r=$?; } 3>&1
[ "$r" = 0 ] || printf '%s\n' "$e"
exit "$r"
"#;

pub const RUN_SCRIPT: &str = r#"{ e=$({ "$@" 1>&3 3>&-; } 2>&1); r=$?; } 3>&1
[ "$r" = 0 ] || printf '%s\n' "$e"
exit "$r"
"#;

pub const LIST_SCRIPT: &str = r#"n=$1
shift
{ { e=$({ "$@" 1>&3 3>&-; } 2>&1); r=$?; } 3>&1; [ "$r" = 0 ] || printf '%s\n' "$e"; printf '@@rc %s\n' "$r"; } | head -n "$n"
"#;

pub const READ_MAX: u64 = CONFIG_MAX_BYTES + 1;
pub const LIST_LINES: usize = CONFIG_LIST_MAX + 2;

#[derive(Debug, Clone, PartialEq)]
pub struct LiftMe {
    pub root: bool,
    pub gnu: bool,
    pub home: String,
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|w| w.to_string()).collect()
}

pub fn resolve_args(path: &str) -> Option<Vec<String>> {
    let p = normalize_path(path)?;
    Some(sudo_n(true, vec!["realpath".to_string(), "--".to_string(), p]))
}

pub fn prelude(path: &str, allow: bool) -> Option<(&'static str, Vec<String>)> {
    let p = normalize_path(path)?;
    let plain = vec!["realpath".to_string(), "--".to_string(), p];
    Some(if allow { (PRELUDE_SCRIPT, sudo_n(true, plain)) } else { (PRELUDE_ROOT_SCRIPT, plain) })
}

pub fn resolve_shown(path: &str, me: &LiftMe) -> Vec<String> {
    sudo_n(!me.root, vec!["realpath".to_string(), "--".to_string(), path.to_string()])
}

fn fmt(me: &LiftMe, tag: &str) -> String {
    if me.gnu {
        format!("{tag} %f %s %u %g %Y %U %G\t%n")
    } else {
        format!("{tag} %Xp %z %u %g %m %Su %Sg\t%N")
    }
}

fn flag(me: &LiftMe) -> String {
    if me.gnu { "-c" } else { "-f" }.to_string()
}

pub fn stat_args(real: &str, me: &LiftMe) -> Option<Vec<String>> {
    let p = normalize_path(real).filter(|p| p == real)?;
    Some(sudo_n(!me.root, vec!["stat".into(), "-L".into(), flag(me), fmt(me, "f"), "--".into(), p]))
}

pub fn read_args(real: &str, me: &LiftMe) -> Option<Vec<String>> {
    let p = normalize_path(real).filter(|p| p == real)?;
    Some(sudo_n(!me.root, vec!["head".into(), "-c".into(), READ_MAX.to_string(), "--".into(), p]))
}

pub fn list_args(dir: &str, me: &LiftMe) -> Option<Vec<String>> {
    let d = normalize_path(dir).filter(|p| p == dir)?;
    let mut w = vec!["find".to_string(), d];
    w.extend(words(&["(", "-path", "*\n*", "-prune", ")"]));
    for (ty, tag, deref) in [("f", "f", false), ("l", "l", true), ("d", "d", false)] {
        w.extend(words(&["-o", "(", "-type", ty, "-exec", "stat"]));
        if deref {
            w.push("-L".into());
        }
        w.extend([flag(me), fmt(me, tag), "{}".into(), "+".into(), ")".into()]);
    }
    Some(sudo_n(!me.root, w))
}

pub fn shown_all(steps: &[Vec<String>]) -> String {
    steps.iter().map(|s| shown(s)).collect::<Vec<_>>().join(" && ")
}

pub fn parse_me(out: &[u8]) -> Option<(LiftMe, &[u8])> {
    let end = out.iter().position(|b| *b == b'\n')?;
    let line = std::str::from_utf8(&out[..end]).ok()?;
    let rest = line.strip_prefix("@@lift ")?;
    let mut f = rest.splitn(3, ' ');
    let uid = f.next()?;
    let gnu = f.next()? == "c";
    let home = f.next().unwrap_or("").to_string();
    Some((LiftMe { root: uid == "0", gnu, home }, &out[end + 1..]))
}

pub fn refused(status: Option<u32>, out: &[u8]) -> bool {
    if status == Some(0) {
        return false;
    }
    let text = String::from_utf8_lossy(out).to_ascii_lowercase();
    text.lines().map(str::trim).any(|l| {
        l.starts_with("sudo:")
            || l.contains("sudo: not found")
            || l.contains("sudo: command not found")
            || l.contains("is not allowed to execute")
            || l.contains("not in the sudoers")
            || l.contains("may not run sudo")
    })
}

pub fn resolved(status: Option<u32>, out: &[u8]) -> Result<String, &'static str> {
    if refused(status, out) {
        return Err("denied");
    }
    if status != Some(0) {
        return Err("absent");
    }
    let text = std::str::from_utf8(out).map_err(|_| "failed")?;
    let line = text.strip_suffix('\n').unwrap_or(text);
    if line.contains('\n') {
        return Err("failed");
    }
    normalize_path(line).filter(|p| p == line).ok_or("failed")
}

pub fn stat_facts(real: &str, out: &[u8]) -> Option<ListedFile> {
    parse_list(&String::from_utf8_lossy(out), &[]).files.into_iter().find(|f| f.path == real && f.kind == "f")
}

pub fn state_only(path: &str, state: &str) -> EditTarget {
    EditTarget { path: path.to_string(), state: state.to_string(), uid: u32::MAX, gid: u32::MAX, ..Default::default() }
}

fn mode_of(m: &str) -> String {
    let m = if m.len() < 3 { format!("{m:0>3}") } else { m.to_string() };
    if (3..=4).contains(&m.len()) && m.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
        m
    } else {
        String::new()
    }
}

pub fn target_of(real: &str, facts: &ListedFile, body: Option<&[u8]>, me: &LiftMe, nonce: &str) -> EditTarget {
    let mut t = EditTarget {
        path: real.to_string(),
        state: "too_big".to_string(),
        size: facts.size,
        mtime: facts.mtime,
        mode: mode_of(&facts.mode),
        uid: facts.uid,
        gid: facts.gid,
        owner: facts.owner.clone(),
        group: facts.group.clone(),
        ..Default::default()
    };
    if let Some(bytes) = body.filter(|_| facts.size <= CONFIG_MAX_BYTES) {
        if bytes.len() as u64 > CONFIG_MAX_BYTES {
            t.size = t.size.max(bytes.len() as u64);
        } else if bytes.contains(&0) {
            t.state = "binary".to_string();
        } else {
            let text = String::from_utf8_lossy(bytes).into_owned();
            t.state = "ok".to_string();
            t.size = bytes.len() as u64;
            t.hash = content_hash(bytes);
            t.utf8 = std::str::from_utf8(bytes).is_ok();
            t.eol = eol_of(&text).to_string();
            t.text = text;
        }
    }
    let how = if me.root { "copy" } else { "sudo" };
    if let Some(tmp) = normalize_path(&me.home).and_then(|h| tmp_path(real, &h, nonce)) {
        if !t.mode.is_empty() {
            t.how = how.to_string();
            t.tmp = tmp;
            t.root = how == "sudo";
        }
    }
    t.editable = t.state == "ok" && t.utf8 && !t.eol.is_empty() && !t.how.is_empty();
    t
}

pub fn listed(dir: &str, out: &[u8]) -> ConfigTree {
    let text = String::from_utf8_lossy(out);
    let mut tree = parse_list(&text, &[]);
    let inside = |p: &str| p.len() > dir.len() && p.starts_with(dir) && p.as_bytes()[dir.len()] == b'/';
    tree.files.retain(|f| inside(&f.path));
    for f in tree.files.iter_mut() {
        f.state = "unreadable".to_string();
    }
    tree.locked.clear();
    tree
}

pub fn list_status(out: &[u8]) -> Option<u32> {
    let text = String::from_utf8_lossy(out);
    text.lines().rev().find_map(|l| l.strip_prefix("@@rc ")).and_then(|v| v.trim().parse().ok())
}

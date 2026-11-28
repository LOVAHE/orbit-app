use crate::parsers::tools::{content_hash, normalize_path, parse_take, CRONTAB};
use crate::safety::{shown_word, sudo_n};
use serde::Serialize;

pub const TMP_SUFFIX: &str = ".orbit-edit";

pub const STEPS_SCRIPT: &str = r#"r=0
i=0
c=
for a do
  i=$((i + 1))
  if [ "$a" = ";" ]; then
    if [ "$r" = 0 ] && [ -n "$c" ]; then
      eval "$c" 2>&1 || r=$?
    fi
    c=
  else
    c="$c \"\${$i}\""
  fi
done
[ -n "$c" ] && eval "$c" >/dev/null 2>&1
exit $r
"#;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct EditTarget {
    pub path: String,
    pub state: String,
    pub size: u64,
    pub mtime: u64,
    pub mode: String,
    pub hash: String,
    pub text: String,
    pub utf8: bool,
    pub eol: String,
    pub uid: u32,
    pub gid: u32,
    pub owner: String,
    pub group: String,
    pub fw: bool,
    pub dw: bool,
    pub how: String,
    pub tmp: String,
    pub root: bool,
    pub editable: bool,
    pub via: String,
}

pub fn open_args(path: &str) -> Option<Vec<String>> {
    let p = normalize_path(path)?;
    (p != CRONTAB).then(|| vec!["open".to_string(), p])
}

fn mode_ok(m: &str) -> bool {
    (3..=4).contains(&m.len()) && m.bytes().all(|b| (b'0'..=b'7').contains(&b))
}

fn id_ok(v: &str) -> Option<u32> {
    (!v.is_empty() && v.len() <= 10 && v.bytes().all(|b| b.is_ascii_digit())).then(|| v.parse().ok()).flatten()
}

fn dir_of(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &path[..i],
    }
}

fn base_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or("")
}

pub fn tmp_path(target: &str, dir: &str, nonce: &str) -> Option<String> {
    let nonce: String = nonce.chars().filter(|c| c.is_ascii_alphanumeric()).take(16).collect();
    if nonce.is_empty() {
        return None;
    }
    let mut name: String = base_of(target).to_string();
    while name.len() > 200 {
        name.pop();
    }
    let dir = if dir == "/" { String::new() } else { normalize_path(dir)? };
    normalize_path(&format!("{dir}/.{name}.{nonce}{TMP_SUFFIX}"))
}

pub fn eol_of(text: &str) -> &'static str {
    if !text.contains('\r') {
        return "lf";
    }
    let b = text.as_bytes();
    let fine = b.iter().enumerate().all(|(i, c)| match c {
        b'\r' => b.get(i + 1) == Some(&b'\n'),
        b'\n' => i > 0 && b[i - 1] == b'\r',
        _ => true,
    });
    if fine { "crlf" } else { "" }
}

pub fn parse_open(out: &[u8], nonce: &str) -> Option<EditTarget> {
    let text = String::from_utf8_lossy(out);
    let line = text.lines().find(|l| l.starts_with("@@edit\t"))?;
    let f: Vec<&str> = line.splitn(11, '\t').collect();
    if f.len() != 11 {
        return None;
    }
    let path = normalize_path(f[10]).filter(|p| p == f[10])?;
    let me = id_ok(f[4]);
    let groups: Vec<u32> = f[5].split(',').filter_map(id_ok).collect();
    let (owner, group) = f[9].split_once(':').unwrap_or(("", ""));
    let mut t = EditTarget {
        path: path.clone(),
        state: "failed".to_string(),
        uid: id_ok(f[1]).unwrap_or(u32::MAX),
        gid: id_ok(f[2]).unwrap_or(u32::MAX),
        mode: if mode_ok(f[3]) { f[3].to_string() } else { String::new() },
        owner: owner.to_string(),
        group: group.to_string(),
        fw: f[6] == "1",
        dw: f[7] == "1",
        ..Default::default()
    };
    if let Some(file) = parse_take(out).into_iter().find(|x| x.path == path) {
        t.state = file.state.clone();
        t.size = file.size;
        t.mtime = file.mtime;
        if t.mode.is_empty() && mode_ok(&file.mode) {
            t.mode = file.mode.clone();
        }
        if file.state == "ok" {
            t.utf8 = content_hash(file.text.as_bytes()) == file.hash;
            t.eol = eol_of(&file.text).to_string();
            t.hash = file.hash;
            t.text = file.text;
        }
    }
    let home = normalize_path(f[8]);
    let known = t.uid != u32::MAX && t.gid != u32::MAX && mode_ok(&t.mode);
    let (how, dir) = if !known {
        ("", None)
    } else if Some(t.uid) == me && groups.contains(&t.gid) && t.dw {
        ("rename", Some(dir_of(&path).to_string()))
    } else if t.fw {
        ("copy", if t.dw { Some(dir_of(&path).to_string()) } else { home.clone() })
    } else {
        ("sudo", home.clone())
    };
    if let Some(tmp) = dir.and_then(|d| tmp_path(&path, &d, nonce)) {
        t.how = how.to_string();
        t.tmp = tmp;
        t.root = how == "sudo";
    }
    t.editable = t.state == "ok" && t.utf8 && !t.eol.is_empty() && !t.how.is_empty();
    Some(t)
}

pub const WRITE_KINDS: &[&str] = &["save.rename", "save.copy", "save.install"];

fn is_tmp(tmp: &str) -> bool {
    let base = base_of(tmp);
    normalize_path(tmp).as_deref() == Some(tmp) && base.starts_with('.') && base.ends_with(TMP_SUFFIX) && base.len() > TMP_SUFFIX.len() + 1
}

pub fn write_steps(kind: &str, target: &str, tmp: &str, meta: &str, sudo: bool) -> Option<Vec<Vec<String>>> {
    if normalize_path(target).as_deref() != Some(target) || !is_tmp(tmp) || tmp == target {
        return None;
    }
    let mut m = meta.split(' ');
    let (mode, uid, gid) = (m.next()?, m.next()?, m.next()?);
    if m.next().is_some() || !mode_ok(mode) {
        return None;
    }
    id_ok(uid)?;
    id_ok(gid)?;
    let s = |w: &[&str]| w.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let mut steps = match kind {
        "save.rename" => {
            if dir_of(tmp) != dir_of(target) {
                return None;
            }
            vec![s(&["chgrp", gid, tmp]), s(&["chmod", mode, tmp]), s(&["mv", "-f", tmp, target])]
        }
        "save.copy" => vec![s(&["cp", tmp, target])],
        "save.install" => {
            vec![sudo_n(sudo, s(&["install", "-o", uid, "-g", gid, "-m", mode, tmp, target]))]
        }
        _ => return None,
    };
    steps.push(s(&["rm", "-f", tmp]));
    Some(steps)
}

pub fn shown_steps(steps: &[Vec<String>]) -> String {
    match steps {
        [one] => one.join(" "),
        [main @ .., last] => {
            let line = |s: &Vec<String>| s.iter().map(|w| shown_word(w)).collect::<Vec<_>>().join(" ");
            format!("{} ; {}", main.iter().map(line).collect::<Vec<_>>().join(" && "), line(last))
        }
        [] => String::new(),
    }
}

pub fn steps_args(steps: &[Vec<String>]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, s) in steps.iter().enumerate() {
        if i > 0 {
            out.push(";".to_string());
        }
        out.extend(s.iter().cloned());
    }
    out
}

use crate::safety::validate_id;
use sha2::{Digest, Sha256};

pub const READ: &[(&str, &[&str])] = &[
    ("metrics", &[crate::SAMPLE_SCRIPT, crate::DETECT_SCRIPT]),
    ("procs", &[crate::ONDEMAND_PROCS_SCRIPT]),
    ("k8s", &[crate::ONDEMAND_K8S_SCRIPT]),
    ("ports", &[crate::ONDEMAND_SOCKETS_SCRIPT]),
];

pub const MARK: &str = "orbit-monitor:";
pub const DENIED: u32 = 126;

pub fn script_hash(script: &str) -> String {
    let digest = Sha256::digest(script.trim_end_matches('\n').as_bytes());
    digest.iter().take(16).map(|b| format!("{:02x}", b)).collect()
}

pub fn forced_script() -> String {
    let hashes: Vec<String> = READ.iter().flat_map(|(_, scripts)| scripts.iter().map(|s| script_hash(s))).collect();
    [
        "LC_ALL=C".to_string(),
        "export LC_ALL".to_string(),
        "set -f".to_string(),
        "no() { echo \"orbit: not allowed\" >&2; exit 126; }".to_string(),
        "ok() { [ -n \"$1\" ] && [ -z \"$(printf \"%s\" \"$1\" | tr -d \"A-Za-z0-9._:@-\")\" ] || no; case \"$1\" in -*) no;; esac; }".to_string(),
        "set -- $(printf \"%s\" \"$SSH_ORIGINAL_COMMAND\" | tr -d \"\\047\")".to_string(),
        format!(
            "case \"$1 $2\" in \
             \"sh -s\") shift 2; [ \"$1\" = \"--\" ] && shift; for a in \"$@\"; do ok \"$a\"; done; \
             s=$(head -c 262144); h=$(printf \"%s\" \"$s\" | {{ sha256sum 2>/dev/null || shasum -a 256 2>/dev/null || openssl dgst -sha256 -r 2>/dev/null; }} | cut -c1-32); \
             [ \"${{#h}}\" = 32 ] || no; case \" {hashes} \" in *\" $h \"*) ;; *) no;; esac; \
             case \"$h $*\" in \"{kube} list\") ;; {kube}*) no;; esac; \
             printf \"%s\\n\" \"$s\" | sh -s -- \"$@\"; exit $?;; \
             \"orbit grants\") echo \"orbit-grants {version}\"; exit 0;; \
             esac",
            hashes = hashes.join(" "),
            kube = script_hash(crate::ONDEMAND_K8S_SCRIPT),
            version = GRANTS_VERSION,
        ),
        "no".to_string(),
    ]
    .join("; ")
}

const SWAP: &str = "if [ -L \"$f\" ]; then cat \"$t\" > \"$f\"; else mv -f \"$t\" \"$f\"; fi";

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn public_key(line: &str) -> Option<(&str, &str)> {
    let mut parts = line.split_whitespace();
    let (kind, body) = (parts.next()?, parts.next()?);
    let fine = kind == "ssh-ed25519" && body.len() >= 60 && body.len() <= 200 && body.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
    fine.then_some((kind, body))
}

pub fn authorized_line(public: &str, tag: &str) -> Option<String> {
    let (kind, body) = public_key(public)?;
    let tag = validate_id(tag).ok()?;
    let script = forced_script();
    if script.contains('\'') || script.contains('!') || script.contains('\n') {
        return None;
    }
    let command = format!("sh -c '{}'", script).replace('"', "\\\"");
    Some(format!("restrict,command=\"{}\" {} {} {}{}", command, kind, body, MARK, tag))
}

pub fn install_command(line: &str, tag: &str) -> Option<String> {
    let tag = validate_id(tag).ok()?;
    if line.contains('\n') {
        return None;
    }
    let script = format!(
        "umask 077; d=\"$HOME/.ssh\"; f=\"$d/authorized_keys\"; t=\"$f.orbit.$$\"; mkdir -p \"$d\"; [ -e \"$f\" ] || : > \"$f\"; \
         LC_ALL=C grep -a -v -F -- \" {mark}{tag}\" \"$f\" > \"$t\"; [ $? -le 1 ] && printf \"%s\\n\" \"$1\" >> \"$t\" && {swap}; r=$?; rm -f \"$t\"; exit $r",
        mark = MARK,
        tag = tag,
        swap = SWAP
    );
    Some(format!("sh -c '{}' orbit {}", script, quote(line)))
}

pub fn remove_command(tag: &str) -> Option<String> {
    let tag = validate_id(tag).ok()?;
    Some(format!(
        "sh -c 'f=\"$HOME/.ssh/authorized_keys\"; t=\"$f.orbit.$$\"; [ -f \"$f\" ] || exit 0; umask 077; LC_ALL=C grep -a -v -F -- \" {mark}{tag}\" \"$f\" > \"$t\"; [ $? -le 1 ] && {swap}; r=$?; rm -f \"$t\"; exit $r'",
        mark = MARK,
        tag = tag,
        swap = SWAP
    ))
}

pub const GRANTS_VERSION: u32 = 2;

pub fn read_grants(out: &str) -> Option<(u32, Vec<String>)> {
    let mut words = out.lines().find(|l| l.starts_with("orbit-grants "))?.split_whitespace();
    if words.next()? != "orbit-grants" {
        return None;
    }
    let version = match words.next()? {
        "1" => 1,
        "2" => 2,
        _ => return None,
    };
    Some((version, words.map(String::from).collect()))
}

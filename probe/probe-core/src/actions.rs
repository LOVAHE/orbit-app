use crate::safety::{shown_word, sudo_n, validate_id, validate_pid};

pub fn unit_name(name: &str) -> Option<&str> {
    let fine = !name.is_empty() && name.len() <= 256 && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'@' | b'_' | b'.' | b':' | b'-')) && !name.starts_with('-');
    fine.then_some(name)
}

fn kube_name(name: &str) -> Option<&str> {
    let fine = !name.is_empty() && name.len() <= 253 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.') && name.as_bytes()[0].is_ascii_alphanumeric();
    fine.then_some(name)
}

pub fn nice_value(text: &str) -> Option<i32> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let fine = !digits.is_empty() && digits.len() <= 2 && digits.bytes().all(|b| b.is_ascii_digit()) && (digits == "0" || !digits.starts_with('0')) && text != "-0";
    fine.then(|| text.parse::<i32>().ok()).flatten().filter(|n| (-20..=19).contains(n))
}

pub fn build_action(kind: &str, a: &str, b: &str, c: &str, sudo: bool) -> Option<Vec<String>> {
    let words: Vec<&str> = match kind {
        "proc.term" | "proc.kill" => {
            validate_pid(a).ok().filter(|pid| *pid > 1)?;
            vec!["kill", if kind == "proc.kill" { "-KILL" } else { "-TERM" }, a]
        }
        "proc.renice" => {
            validate_pid(a).ok().filter(|pid| *pid > 1)?;
            nice_value(b)?;
            vec!["renice", b, "-p", a]
        }
        "unit.start" | "unit.stop" | "unit.restart" => vec!["systemctl", &kind[5..], unit_name(a)?],
        "unit.reload" => vec!["systemctl", "reload", unit_name(a)?],
        "ctn.start" | "ctn.stop" | "ctn.restart" => {
            let engine = ["docker", "podman"].into_iter().find(|e| *e == c)?;
            vec![engine, &kind[4..], validate_id(a).ok()?]
        }
        "pod.delete" | "work.restart" => {
            let mut words: Vec<&str> = match c {
                "kubectl" => vec!["kubectl"],
                "k3s kubectl" => vec!["k3s", "kubectl"],
                "microk8s kubectl" => vec!["microk8s", "kubectl"],
                _ => return None,
            };
            let (ns, name) = (kube_name(a)?, b);
            if kind == "pod.delete" {
                words.extend(["delete", "pod", "-n", ns, kube_name(name)?]);
            } else {
                let (res, target) = name.split_once('/')?;
                ["deployment", "statefulset", "daemonset"].into_iter().find(|k| *k == res)?;
                kube_name(target)?;
                words.extend(["rollout", "restart", name, "-n", ns]);
            }
            words
        }
        _ => return None,
    };
    Some(sudo_n(sudo, words.into_iter().map(String::from).collect()))
}

pub fn build_steps(kind: &str, a: &str, b: &str, c: &str, sudo: bool) -> Option<Vec<Vec<String>>> {
    if crate::edit::WRITE_KINDS.contains(&kind) {
        return crate::edit::write_steps(kind, a, b, c, sudo);
    }
    build_action(kind, a, b, c, sudo).map(|w| vec![w])
}

pub fn shown(words: &[String]) -> String {
    words.iter().map(|w| shown_word(w)).collect::<Vec<_>>().join(" ")
}

pub const MAX_SECTION_BYTES: usize = 256 * 1024;
pub const MIN_INTERVAL_MS: u64 = 200;
pub const MAX_INTERVAL_MS: u64 = 300_000;

pub fn validate_id(s: &str) -> Result<&str, &'static str> {
    if s.is_empty() || s.len() > 128 {
        return Err("invalid identifier length");
    }
    if s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    {
        Ok(s)
    } else {
        Err("identifier contains disallowed characters")
    }
}

pub fn validate_pid(s: &str) -> Result<u32, &'static str> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err("invalid pid");
    }
    if s.len() > 7 {
        return Err("pid out of range");
    }
    s.parse::<u32>().map_err(|_| "pid out of range")
}

pub fn clamp_interval_ms(ms: u64) -> u64 {
    if ms == 0 {
        0
    } else {
        ms.clamp(MIN_INTERVAL_MS, MAX_INTERVAL_MS)
    }
}

pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            continue;
        }
        if ch == '\r' || (!ch.is_control() || ch == '\n' || ch == '\t') {
            if ch != '\r' {
                out.push(ch);
            }
        }
    }
    out
}

pub const SUDO_ALLOWLIST: &[&str] = &[
    "ufw status verbose",
    "ufw show added",
    "firewall-cmd --list-all-zones",
    "firewall-cmd --info-service=<service>",
    "firewall-cmd --permanent --list-all-zones",
    "firewall-cmd --permanent --info-service=<service>",
    "firewall-offline-cmd --list-all-zones",
    "firewall-offline-cmd --get-default-zone",
    "firewall-offline-cmd --info-service=<service>",
    "nft -j list ruleset",
    "iptables -S",
    "ip6tables -S",
    "timeout 5 true",
    "smartctl -n standby,7,9 -d <type> -i -j <device>",
    "smartctl -n standby,7,9 -d <type> -j -H -A -i <device>",
    "smartctl -n standby,7 -d <type> -i -j <device>",
    "smartctl -n standby,7 -d <type> -j -H -A -i <device>",
    "sleep 1",
    "nvme smart-log <device> -o json",
    "vgs --readonly --reportformat json --units b --nosuffix -o vg_name,vg_size,vg_free,pv_count,lv_count",
    "lvs --readonly --reportformat json --units b --nosuffix -o lv_name,vg_name,lv_size,lv_attr",
    "pvs --readonly --reportformat json --units b --nosuffix -o pv_name,vg_name,pv_size,pv_free",
    "vgs --readonly --noheadings --separator | --units b --nosuffix -o vg_name,vg_size,vg_free,pv_count,lv_count",
    "lvs --readonly --noheadings --separator | --units b --nosuffix -o lv_name,vg_name,lv_size,lv_attr",
    "pvs --readonly --noheadings --separator | --units b --nosuffix -o pv_name,vg_name,pv_size,pv_free",
    "btrfs device stats <mount>",
    "btrfs filesystem usage -b <mount>",
];

pub fn shq(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

pub fn shown_word(w: &str) -> String {
    if !w.is_empty() && w.bytes().all(|b| b.is_ascii_alphanumeric() || b"@%+=:,./_-".contains(&b)) {
        w.to_string()
    } else {
        shq(w)
    }
}

pub fn sudo_n(sudo: bool, cmd: Vec<String>) -> Vec<String> {
    if !sudo {
        return cmd;
    }
    let mut out = vec!["sudo".to_string(), "-n".to_string()];
    out.extend(cmd);
    out
}

pub const SUDO_OFF: &str = "sudo_off";

fn elevator(word: &str) -> bool {
    matches!(word.rsplit('/').next().unwrap_or(word), "sudo" | "doas")
}

pub fn elevates(steps: &[Vec<String>]) -> bool {
    steps.iter().any(|s| s.first().is_some_and(|w| elevator(w)))
}

pub fn sudo_gate(allow: bool, steps: Vec<Vec<String>>) -> Result<Vec<Vec<String>>, &'static str> {
    if !allow && elevates(&steps) {
        return Err(SUDO_OFF);
    }
    Ok(steps)
}

pub fn starts_elevated(command: &str) -> bool {
    command.split_whitespace().next().is_some_and(elevator)
}

pub fn command_elevates(command: &str) -> bool {
    command.split(|c: char| c.is_whitespace() || ";&|()`$'\"<>{}".contains(c)).any(|w| !w.is_empty() && elevator(w))
}

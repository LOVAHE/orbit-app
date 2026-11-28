use super::{check_kind, replace_span, trim_end, Def, Entry, Format, Item, Want, HEAD};
use std::collections::BTreeMap;

const SSHD_KEYS: &[&str] = &[
    "acceptenv", "addressfamily", "allowagentforwarding", "allowgroups", "allowstreamlocalforwarding", "allowtcpforwarding", "allowusers", "authenticationmethods",
    "authorizedkeyscommand", "authorizedkeyscommanduser", "authorizedkeysfile", "authorizedprincipalscommand", "authorizedprincipalscommanduser", "authorizedprincipalsfile",
    "banner", "casignaturealgorithms", "challengeresponseauthentication", "channeltimeout", "chrootdirectory", "ciphers", "clientalivecountmax", "clientaliveinterval",
    "compression", "debianbanner", "denygroups", "denyusers", "disableforwarding", "exposeauthinfo", "fingerprinthash", "forcecommand", "gatewayports",
    "gssapiauthentication", "gssapicleanupcredentials", "gssapikexalgorithms", "gssapikeyexchange", "gssapistorecredentialsonrekey", "gssapistrictacceptorcheck",
    "hostbasedacceptedalgorithms", "hostbasedauthentication", "hostbasedusesnamefrompacketonly", "hostcertificate", "hostkey", "hostkeyagent", "hostkeyalgorithms",
    "ignorerhosts", "ignoreuserknownhosts", "include", "ipqos", "kbdinteractiveauthentication", "kerberosauthentication", "kerberosgetafstoken", "kerberosorlocalpasswd",
    "kerberosticketcleanup", "kexalgorithms", "listenaddress", "logingracetime", "loglevel", "logverbose", "macs", "match", "maxauthtries", "maxsessions", "maxstartups",
    "modulifile", "pamservicename", "passwordauthentication", "permitemptypasswords", "permitlisten", "permitopen", "permitrootlogin", "permittty", "permittunnel",
    "permituserenvironment", "permituserrc", "persourcemaxstartups", "persourcenetblocksize", "persourcepenalties", "persourcepenaltyexemptlist", "pidfile", "port",
    "printlastlog", "printmotd", "protocol", "pubkeyacceptedalgorithms", "pubkeyacceptedkeytypes", "pubkeyauthentication", "pubkeyauthoptions", "rdomain",
    "refuseconnection", "rekeylimit", "requiredrsasize", "revokedkeys", "securitykeyprovider", "setenv", "streamlocalbindmask", "streamlocalbindunlink", "strictmodes",
    "subsystem", "syslogfacility", "tcpkeepalive", "trustedusercakeys", "unusedconnectiontimeout", "usedns", "usepam", "useprivilegeseparation", "versionaddendum",
    "x11displayoffset", "x11forwarding", "x11uselocalhost", "xauthlocation",
];

const SSH_KEYS: &[&str] = &[
    "addkeystoagent", "addressfamily", "batchmode", "bindaddress", "bindinterface", "canonicaldomains", "canonicalizefallbacklocal", "canonicalizehostname",
    "canonicalizemaxdots", "canonicalizepermittedcnames", "casignaturealgorithms", "certificatefile", "challengeresponseauthentication", "channeltimeout", "checkhostip",
    "ciphers", "clearallforwardings", "compression", "connectionattempts", "connecttimeout", "controlmaster", "controlpath", "controlpersist", "dynamicforward",
    "enableescapecommandline", "enablesshkeysign", "escapechar", "exitonforwardfailure", "fingerprinthash", "forkafterauthentication", "forwardagent", "forwardx11",
    "forwardx11timeout", "forwardx11trusted", "gatewayports", "globalknownhostsfile", "gssapiauthentication", "gssapidelegatecredentials", "gssapikexalgorithms",
    "gssapikeyexchange", "gssapirenewalforcesrekey", "gssapitrustdns", "hashknownhosts", "host", "hostbasedacceptedalgorithms", "hostbasedauthentication",
    "hostkeyalgorithms", "hostkeyalias", "hostname", "identitiesonly", "identityagent", "identityfile", "ignoreunknown", "include", "ipqos",
    "kbdinteractiveauthentication", "kbdinteractivedevices", "kexalgorithms", "knownhostscommand", "localcommand", "localforward", "loglevel", "logverbose", "macs",
    "match", "nohostauthenticationforlocalhost", "numberofpasswordprompts", "obscurekeystroketiming", "passwordauthentication", "permitlocalcommand", "permitremoteopen",
    "pkcs11provider", "port", "preferredauthentications", "proxycommand", "proxyjump", "proxyusefdpass", "pubkeyacceptedalgorithms", "pubkeyacceptedkeytypes",
    "pubkeyauthentication", "rekeylimit", "remotecommand", "remoteforward", "requesttty", "requiredrsasize", "revokedhostkeys", "securitykeyprovider", "sendenv",
    "serveralivecountmax", "serveraliveinterval", "sessiontype", "setenv", "stdinnull", "streamlocalbindmask", "streamlocalbindunlink", "stricthostkeychecking",
    "syslogfacility", "tag", "tcpkeepalive", "tunnel", "tunneldevice", "updatehostkeys", "user", "userknownhostsfile", "verifyhostkeydns", "visualhostkey",
    "xauthlocation",
];

const YN: &[&str] = &["yes", "no"];

fn spec(f: Format, k: &str) -> (&'static str, &'static [&'static str], bool) {
    let both = match k {
        "passwordauthentication" | "pubkeyauthentication" | "kbdinteractiveauthentication" | "challengeresponseauthentication" | "gssapiauthentication"
        | "hostbasedauthentication" | "tcpkeepalive" => Some(("bool", YN)),
        "port" => Some(("num", &[][..])),
        "loglevel" => Some(("enum", &["QUIET", "FATAL", "ERROR", "INFO", "VERBOSE", "DEBUG", "DEBUG1", "DEBUG2", "DEBUG3"][..])),
        "addressfamily" => Some(("enum", &["any", "inet", "inet6"][..])),
        "fingerprinthash" => Some(("enum", &["md5", "sha256"][..])),
        _ => None,
    };
    let lab = |x: (&'static str, &'static [&'static str])| (x.0, x.1, f == Format::Sshd && LABELED.contains(&k));
    if let Some(x) = both {
        return lab(x);
    }
    let x = if f == Format::Sshd {
        match k {
            "x11forwarding" | "usepam" | "permitemptypasswords" | "allowagentforwarding" | "printmotd" | "printlastlog" | "usedns" | "strictmodes" | "permittty"
            | "disableforwarding" | "exposeauthinfo" | "ignoreuserknownhosts" | "x11uselocalhost" | "kerberosauthentication" | "permituserrc"
            | "gssapicleanupcredentials" => ("bool", YN),
            "permitrootlogin" => ("enum", &["yes", "prohibit-password", "forced-commands-only", "no"][..]),
            "allowtcpforwarding" | "allowstreamlocalforwarding" => ("enum", &["yes", "no", "local", "remote", "all"][..]),
            "gatewayports" => ("enum", &["yes", "no", "clientspecified"][..]),
            "permittunnel" => ("enum", &["yes", "point-to-point", "ethernet", "no"][..]),
            "compression" => ("enum", &["yes", "delayed", "no"][..]),
            "ignorerhosts" => ("enum", &["yes", "shosts-only", "no"][..]),
            "syslogfacility" => ("enum", &["DAEMON", "USER", "AUTH", "AUTHPRIV", "LOCAL0", "LOCAL1", "LOCAL2", "LOCAL3", "LOCAL4", "LOCAL5", "LOCAL6", "LOCAL7"][..]),
            "maxauthtries" | "maxsessions" | "clientaliveinterval" | "clientalivecountmax" | "x11displayoffset" => ("num", &[][..]),
            _ => ("text", &[][..]),
        }
    } else {
        match k {
            "forwardagent" | "forwardx11" | "forwardx11trusted" | "batchmode" | "identitiesonly" | "hashknownhosts" | "checkhostip" | "exitonforwardfailure"
            | "clearallforwardings" | "permitlocalcommand" | "visualhostkey" | "compression" | "enablesshkeysign" | "nohostauthenticationforlocalhost" | "gssapidelegatecredentials" => ("bool", YN),
            "stricthostkeychecking" => ("enum", &["yes", "accept-new", "no", "ask"][..]),
            "requesttty" => ("enum", &["yes", "no", "force", "auto"][..]),
            "controlmaster" => ("enum", &["yes", "no", "ask", "auto", "autoask"][..]),
            "serveraliveinterval" | "serveralivecountmax" | "connecttimeout" | "connectionattempts" | "numberofpasswordprompts" => ("num", &[][..]),
            _ => ("text", &[][..]),
        }
    };
    lab(x)
}

const LABELED: &[&str] = &[
    "port", "listenaddress", "permitrootlogin", "passwordauthentication", "pubkeyauthentication", "kbdinteractiveauthentication", "permitemptypasswords",
    "maxauthtries", "maxsessions", "logingracetime", "clientaliveinterval", "clientalivecountmax", "x11forwarding", "allowusers", "allowgroups", "denyusers",
    "allowtcpforwarding", "allowagentforwarding", "usepam", "printmotd", "loglevel", "usedns", "banner", "authorizedkeysfile", "subsystem",
];

fn keys(f: Format) -> &'static [&'static str] {
    if f == Format::Sshd {
        SSHD_KEYS
    } else {
        SSH_KEYS
    }
}

pub(super) fn known(f: Format, k: &str) -> bool {
    keys(f).contains(&k.to_ascii_lowercase().as_str())
}

pub(super) fn canon(k: &str) -> String {
    let l = k.to_ascii_lowercase();
    if l == "challengeresponseauthentication" {
        "kbdinteractiveauthentication".to_string()
    } else {
        l
    }
}

fn fits(ctl: &str, opts: &[&str], v: &str) -> bool {
    match ctl {
        "num" => !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()),
        "bool" | "enum" => opts.contains(&v),
        _ => true,
    }
}

pub(super) fn active(f: Format, line: &str, s: usize, strict: bool) -> Option<Entry> {
    let b = line.as_bytes();
    let mut i = s;
    while i < b.len() && b[i].is_ascii_alphanumeric() {
        i += 1;
    }
    if i == s || i >= b.len() || !(b[i] == b' ' || b[i] == b'\t' || b[i] == b'=') {
        return None;
    }
    let lower = line[s..i].to_ascii_lowercase();
    let mut j = i;
    while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
        j += 1;
    }
    if j < b.len() && b[j] == b'=' {
        j += 1;
        while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
            j += 1;
        }
    }
    let e = trim_end(line, j, b.len());
    if e <= j {
        return None;
    }
    if !keys(f).contains(&lower.as_str()) {
        return None;
    }
    if strict {
        let (ctl, opts, _) = spec(f, &lower);
        if !fits(ctl, opts, &line[j..e]) {
            return None;
        }
    }
    let head = lower == "match" || (f == Format::Ssh && lower == "host");
    Some(Entry { on: true, mark: (0, 0), spans: vec![(s, i), (j, e)], sub: if head { HEAD } else { 0 }, q: 0 })
}

pub(super) fn fill(f: Format, it: &mut Item, line: &str, e: &Entry) {
    it.kind = "set";
    it.name = line[e.spans[0].0..e.spans[0].1].to_string();
    it.value = line[e.spans[1].0..e.spans[1].1].to_string();
    let lower = it.name.to_ascii_lowercase();
    let (ctl, opts, labeled) = spec(f, &lower);
    if fits(ctl, opts, &it.value) {
        it.ctl = ctl;
        it.opts = opts.iter().map(|s| s.to_string()).collect();
    }
    if labeled {
        it.label = Some(format!("fm.k.{lower}"));
    }
}

pub(super) fn set(f: Format, line: &str, e: &Entry, k: &str, v: &str) -> Result<String, &'static str> {
    if k != "value" {
        return Err("unknown");
    }
    let v = v.trim();
    if v.is_empty() {
        return Err("required");
    }
    if e.sub == HEAD {
        check_kind(if f == Format::Ssh && line[e.spans[0].0..e.spans[0].1].eq_ignore_ascii_case("host") { "pat" } else { "crit" }, v)?;
    } else {
        let (ctl, _, _) = spec(f, &line[e.spans[0].0..e.spans[0].1].to_ascii_lowercase());
        if ctl == "num" && !fits("num", &[], v) {
            return Err("number");
        }
    }
    Ok(replace_span(line, e.spans[1], v, false))
}

pub(super) fn render(rf: Option<(&str, &Entry)>, key: &str, val: &str, indent: Option<&str>) -> String {
    let (ind, sep) = match rf {
        Some((l, e)) => {
            let sep = &l[e.spans[0].1..e.spans[1].0];
            let sep = if sep.len() > 1 && sep.bytes().all(|c| c == b' ') {
                let col = l[e.spans[0].0..e.spans[1].0].chars().count();
                " ".repeat(col.saturating_sub(key.chars().count()).max(1))
            } else {
                sep.to_string()
            };
            (l[..e.spans[0].0].to_string(), sep)
        }
        None => (String::new(), " ".to_string()),
    };
    format!("{}{key}{sep}{val}", indent.map(str::to_string).unwrap_or(ind))
}

const SSHD_DEFS: &[Def] = &[
    Def { id: "blank", block: false, top: false, fields: &[("name", "kname", true, ""), ("value", "word", true, "")] },
    Def { id: "keys", block: false, top: true, fields: &[] },
    Def { id: "noroot", block: false, top: true, fields: &[] },
    Def { id: "alive", block: false, top: true, fields: &[("interval", "num", false, "60"), ("count", "num", false, "3")] },
    Def { id: "users", block: false, top: true, fields: &[("users", "users", true, "")] },
    Def { id: "port", block: false, top: true, fields: &[("port", "port", true, "")] },
    Def { id: "block", block: true, top: false, fields: &[("crit", "crit", true, "")] },
    Def { id: "sftp", block: true, top: false, fields: &[("group", "user", true, ""), ("dir", "chroot", false, "%h")] },
];

const SSH_DEFS: &[Def] = &[
    Def { id: "blank", block: false, top: false, fields: &[("name", "kname", true, ""), ("value", "word", true, "")] },
    Def { id: "block", block: true, top: false, fields: &[("hosts", "pat", true, "")] },
];

pub(super) fn defs(f: Format) -> &'static [Def] {
    if f == Format::Sshd {
        SSHD_DEFS
    } else {
        SSH_DEFS
    }
}

pub(super) fn produce(f: Format, id: &str, v: &BTreeMap<&'static str, String>) -> Vec<Want> {
    let s = |k: &str, x: &str| Want::Set(k.to_string(), x.to_string());
    let g = |k: &str| v.get(k).cloned().unwrap_or_default();
    match id {
        "blank" => vec![s(&g("name"), &g("value"))],
        "keys" => vec![s("PasswordAuthentication", "no"), s("KbdInteractiveAuthentication", "no"), s("PubkeyAuthentication", "yes")],
        "noroot" => vec![s("PermitRootLogin", "no")],
        "alive" => vec![s("ClientAliveInterval", &g("interval")), s("ClientAliveCountMax", &g("count"))],
        "users" => vec![s("AllowUsers", &g("users"))],
        "port" => vec![s("Port", &g("port"))],
        "block" if f == Format::Ssh => vec![Want::Block("Host".into(), g("hosts"), Vec::new())],
        "block" => vec![Want::Block("Match".into(), g("crit"), Vec::new())],
        "sftp" => vec![Want::Block(
            "Match".into(),
            format!("Group {}", g("group")),
            vec![
                ("ChrootDirectory".into(), g("dir")),
                ("ForceCommand".into(), "internal-sftp".into()),
                ("AllowTcpForwarding".into(), "no".into()),
                ("X11Forwarding".into(), "no".into()),
            ],
        )],
        _ => Vec::new(),
    }
}

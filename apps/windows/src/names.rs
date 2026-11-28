const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];
const MAX_CHARS: usize = 200;
const FALLBACK: &str = "download";

pub fn file_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(MAX_CHARS)
        .collect();
    let cleaned = cleaned
        .trim()
        .trim_end_matches(['.', ' '])
        .trim_start()
        .to_string();
    if cleaned.is_empty() || cleaned.chars().all(|c| c == '.' || c == '_') {
        return FALLBACK.to_string();
    }
    let stem = cleaned.split('.').next().unwrap_or("").trim_end();
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem)) {
        return format!("_{cleaned}");
    }
    cleaned
}

pub fn extension(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty()
        || ext.is_empty()
        || ext.len() > 16
        || !ext.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return None;
    }
    Some(ext.to_ascii_lowercase())
}

pub fn crlf(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 16);
    let mut previous = '\0';
    for c in text.chars() {
        if c == '\n' && previous != '\r' {
            out.push('\r');
        }
        out.push(c);
        previous = c;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_ordinary_names() {
        assert_eq!(file_name("nginx.conf"), "nginx.conf");
        assert_eq!(file_name("备份 2026-11-28.json"), "备份 2026-11-28.json");
        assert_eq!(file_name("  report.tar.gz "), "report.tar.gz");
    }

    #[test]
    fn strips_paths_and_forbidden_characters() {
        assert_eq!(file_name("../../etc/passwd"), "passwd");
        assert_eq!(file_name("C:\\Windows\\win.ini"), "win.ini");
        assert_eq!(file_name("a:b*c?.txt"), "a_b_c_.txt");
        assert_eq!(file_name("line\nbreak.txt"), "line_break.txt");
        assert_eq!(file_name("trailing... "), "trailing");
    }

    #[test]
    fn avoids_reserved_and_empty_names() {
        assert_eq!(file_name("CON"), "_CON");
        assert_eq!(file_name("nul.txt"), "_nul.txt");
        assert_eq!(file_name("lpt1 .log"), "_lpt1 .log");
        assert_eq!(file_name("console.log"), "console.log");
        assert_eq!(file_name(""), "download");
        assert_eq!(file_name("..."), "download");
        assert_eq!(file_name("dir/"), "download");
    }

    #[test]
    fn limits_length() {
        assert_eq!(file_name(&"x".repeat(500)).chars().count(), MAX_CHARS);
    }

    #[test]
    fn finds_extensions() {
        assert_eq!(extension("a.TXT").as_deref(), Some("txt"));
        assert_eq!(extension("a.tar.gz").as_deref(), Some("gz"));
        assert_eq!(extension(".bashrc"), None);
        assert_eq!(extension("noext"), None);
        assert_eq!(extension("a.b c"), None);
    }

    #[test]
    fn converts_line_endings() {
        assert_eq!(crlf("a\nb\r\nc\n"), "a\r\nb\r\nc\r\n");
        assert_eq!(crlf("plain"), "plain");
        assert_eq!(crlf("\n\n"), "\r\n\r\n");
    }
}

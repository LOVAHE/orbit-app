use crate::fetch::blob_id_ok;
use serde::Deserialize;

const MAX_TEXT: usize = 32 * 1024 * 1024;
const MAX_NAME: usize = 1024;

pub const SCRIPT: &str = r#"(() => {
  if (window.top !== window || window.OrbitShell) return;
  const view = window.chrome && window.chrome.webview;
  if (!view) return;
  const post = message => view.postMessage(message);
  const text = value => (value === undefined || value === null ? "" : String(value));
  Object.defineProperty(window, "OrbitShell", {
    value: Object.freeze({
      save: (id, name) => post({ kind: "save", id: text(id), name: text(name) }),
      copy: value => post({ kind: "copy", text: text(value) }),
      open: url => post({ kind: "open", url: text(url) }),
      haptic: () => {},
    }),
  });
  const scheme = matchMedia("(prefers-color-scheme: dark)");
  let last = null;
  const theme = () => {
    const root = document.documentElement;
    const set = root ? root.dataset.theme : undefined;
    const dark = set === "dark" || (set !== "light" && scheme.matches);
    if (dark !== last) {
      last = dark;
      post({ kind: "theme", dark });
    }
  };
  scheme.addEventListener("change", theme);
  new MutationObserver(theme).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ["data-theme"] });
  theme();
  const pointer = event => {
    if (event.button !== 3 && event.button !== 4) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.type === "mouseup" && event.button === 3 && window.OrbitPage) window.OrbitPage.back();
  };
  addEventListener("mousedown", pointer, true);
  addEventListener("mouseup", pointer, true);
})();"#;

pub const BACK: &str = "window.OrbitPage ? window.OrbitPage.back() : false";

pub const RESUME: &str = "window.dispatchEvent(new Event(\"orbit:resume\"))";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Message {
    Save { id: String, name: String },
    Copy { text: String },
    Open { url: String },
    Theme { dark: bool },
}

pub fn parse(json: &str) -> Option<Message> {
    if json.len() > MAX_TEXT * 6 + 64 {
        return None;
    }
    let message: Message = serde_json::from_str(json).ok()?;
    let valid = match &message {
        Message::Save { id, name } => blob_id_ok(id) && name.len() <= MAX_NAME,
        Message::Copy { text } => text.len() <= MAX_TEXT,
        Message::Open { url } => url.len() <= 8192,
        Message::Theme { .. } => true,
    };
    valid.then_some(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_each_kind() {
        assert_eq!(
            parse(r#"{"kind":"save","id":"Ab3_-x","name":"report.txt"}"#),
            Some(Message::Save {
                id: "Ab3_-x".into(),
                name: "report.txt".into()
            })
        );
        assert_eq!(
            parse(r#"{"kind":"copy","text":"ls -la\n"}"#),
            Some(Message::Copy {
                text: "ls -la\n".into()
            })
        );
        assert_eq!(
            parse(r#"{"kind":"open","url":"https://example.com/"}"#),
            Some(Message::Open {
                url: "https://example.com/".into()
            })
        );
        assert_eq!(
            parse(r#"{"kind":"theme","dark":true}"#),
            Some(Message::Theme { dark: true })
        );
    }

    #[test]
    fn rejects_malformed_messages() {
        for bad in [
            "",
            "null",
            "\"save\"",
            r#"{"kind":"haptic"}"#,
            r#"{"kind":"save","id":"../etc","name":"x"}"#,
            r#"{"kind":"save","id":"","name":"x"}"#,
            r#"{"kind":"save","id":"a b","name":"x"}"#,
            r#"{"kind":"save","name":"x"}"#,
            r#"{"kind":"copy","text":5}"#,
            r#"{"kind":"theme","dark":"yes"}"#,
            r#"{"kind":"open","url":"https://a/","extra":1}"#,
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        let long = format!(
            r#"{{"kind":"save","id":"a","name":"{}"}}"#,
            "n".repeat(2000)
        );
        assert_eq!(parse(&long), None);
    }

    #[test]
    fn script_defines_the_contract() {
        for name in [
            "save: (id, name)",
            "copy: value",
            "open: url",
            "haptic: ()",
            "OrbitShell",
            "chrome.webview",
            "Object.freeze",
        ] {
            assert!(SCRIPT.contains(name), "{name}");
        }
        assert!(RESUME.contains("orbit:resume"));
        assert!(BACK.contains("OrbitPage.back()"));
    }
}

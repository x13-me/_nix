// The one failure vocabulary crossing the module seams: a status (the same
// codes decide --bool exits with) plus a human-readable message that never
// contains credential material. Callers classify; nobody re-parses text.

use crate::{STATUS_LOCAL, STATUS_UPSTREAM};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Usage, config, route, auth or transport problem: exit 3.
    Local(String),
    /// Upstream timeout, upstream error or invalid upstream response: exit 4.
    Upstream(String),
}

impl Failure {
    pub fn local(msg: impl Into<String>) -> Failure {
        Failure::Local(msg.into())
    }

    pub fn upstream(msg: impl Into<String>) -> Failure {
        Failure::Upstream(msg.into())
    }

    pub fn status(&self) -> u32 {
        match self {
            Failure::Local(_) => STATUS_LOCAL,
            Failure::Upstream(_) => STATUS_UPSTREAM,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Failure::Local(m) | Failure::Upstream(m) => m,
        }
    }
}

/// Strips the credential key from any text that is about to reach a
/// message. The key is never placed in a message by construction; this
/// removes it if an upstream echoes a header back, and also masks a
/// char-safe prefix of a long key so a snippet cap cannot leak a
/// truncated copy. An empty key redacts nothing (none routes have no key).
pub fn redact_key(text: &str, key: &str) -> String {
    if key.is_empty() {
        return text.to_string();
    }
    let mut out = text.replace(key, "[redacted]");
    let chars = key.chars().count();
    if chars > 24 {
        let head: String = key.chars().take(chars / 2).collect();
        if out.contains(&head) {
            out = out.replace(&head, "[redacted]");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::redact_key;

    #[test]
    fn redaction_strips_a_present_key() {
        let key = "dummy-key-0123456789abcdef";
        let out = redact_key(&format!("upstream echoed {key} back"), key);
        assert!(!out.contains(key), "got: {out}");
        assert!(out.contains("[redacted]"));
    }

    #[test]
    fn redaction_masks_a_truncated_key() {
        // The message holds only the first 20 bytes of a 35-char key: the
        // full-key replace misses it, the char-safe prefix must not.
        let key = "dummy-key-0123456789abcdefghijklmnop";
        let partial = &key[..20];
        let out = redact_key(&format!("partial {partial} here"), key);
        assert!(!out.contains(partial), "got: {out}");
    }

    #[test]
    fn redaction_is_char_safe_for_multibyte_keys() {
        // 30 two-byte chars: a byte-midpoint slice of this key panics;
        // the char-based prefix must not.
        let key = "ключдлинныйключдлинныйключ00";
        assert!(key.chars().count() > 24);
        let text = format!("заголовок содержит {key} целиком");
        let out = redact_key(&text, key);
        assert!(!out.contains(key), "got: {out}");
        assert!(out.contains("[redacted]"));
    }

    #[test]
    fn redaction_masks_a_truncated_multibyte_key() {
        let key = "ключдлинныйключдлинныйключ00";
        // A char-truncated leak: take 18 of the 30 chars.
        let partial: String = key.chars().take(18).collect();
        let out = redact_key(&format!("обрывок {partial} остался"), key);
        assert!(!out.contains(&partial), "got: {out}");
    }

    #[test]
    fn redaction_leaves_clean_text_and_empty_keys_alone() {
        assert_eq!(redact_key("nothing here", "sk-dummy"), "nothing here");
        // An empty key (an authHeader none route) must not rewrite the text.
        let text = "transport to route 'main' failed";
        assert_eq!(redact_key(text, ""), text);
    }

    #[test]
    fn redaction_keeps_short_keys_off_without_prefix_masking() {
        // 10 chars: below the prefix-masking threshold, so unrelated
        // substrings of the text survive untouched.
        let key = "shortdummy";
        let out = redact_key("the dummy key was shortdummy here", key);
        assert!(!out.contains("shortdummy"), "got: {out}");
        assert!(out.contains("the dummy key was"), "got: {out}");
    }
}

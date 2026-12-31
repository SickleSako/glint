use crate::Rect;
use regex::Regex;
use std::sync::LazyLock;
#[derive(Clone, Debug)]
pub struct OcrWord {
    pub text: String,
    pub rect: Rect,
}
#[derive(Clone, Debug, Default)]
pub struct OcrResult {
    pub full_text: String,
    pub words: Vec<OcrWord>,
}
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
    r"(?i-u)(?:sk-(?:proj-)?[a-z0-9_-]{12,}|gh[pousr]_[a-z0-9_]{12,}|github_pat_[a-z0-9_]{12,}|AKIA[A-Z0-9]{16}|AIza[\w-]{30,}|",
    r"eyJ[\w-]+\.[\w-]+\.[\w-]+|[\w.+-]+@[\w.-]+\.[a-z]{2,}|(?:api[_-]?key|token|secret)[:=][a-z0-9._~+/=-]{6,})"
)).expect("valid secret patterns")
});
pub fn find_sensitive_spans(words: &[OcrWord]) -> Vec<Rect> {
    let mut spans = vec![];
    let mut next = false;
    for w in words {
        let s = w.text.trim_matches(|c: char| "()[]<>;,\"'".contains(c));
        let ip = s
            .trim_end_matches('.')
            .parse::<std::net::Ipv4Addr>()
            .is_ok();
        let label = s.trim_end_matches([':', '=']).to_ascii_lowercase();
        if next || ip || SECRET.is_match(s) {
            spans.push(w.rect.inset(-3))
        }
        next = matches!(
            label.as_str(),
            "bearer" | "api_key" | "apikey" | "api-key" | "token" | "secret"
        ) || (next && matches!(s, ":" | "="));
    }
    spans
}

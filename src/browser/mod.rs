pub mod cookies;
pub mod webview2;

pub fn normalize_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "https://www.google.com/imghp".to_string();
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return trimmed.to_string();
    }
    if trimmed.contains('.') && !trimmed.contains(' ') {
        return format!("https://{trimmed}");
    }
    let q = urlencoding::encode(trimmed);
    format!("https://www.google.com/search?tbm=isch&q={q}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_urls_and_queries() {
        assert_eq!(normalize_url(""), "https://www.google.com/imghp");
        assert_eq!(normalize_url("pexels.com"), "https://pexels.com");
        assert_eq!(normalize_url("https://example.com/a"), "https://example.com/a");
        assert_eq!(
            normalize_url("film grain overlay"),
            "https://www.google.com/search?tbm=isch&q=film%20grain%20overlay"
        );
    }
}

//! The file names of downloads.

/// The name a browser saves the download under: no path parts, quotes or
/// control characters, no leading dots. `None` when nothing is left.
pub fn sanitize_file_name(name: &str) -> Option<String> {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control()
                || matches!(
                    c,
                    '/' | '\\' | '"' | ';' | ':' | '<' | '>' | '|' | '?' | '*' | '%'
                )
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned
        .trim()
        .trim_start_matches('.')
        .trim_end()
        .to_string();
    // Without a `..` anywhere, however the dots ended up next to each other.
    let cleaned = cleaned.replace("..", "_");
    (!cleaned.is_empty()).then_some(cleaned)
}

/// A `Content-Disposition` value: an ASCII fallback plus the UTF-8 name
/// (RFC 6266 / 5987).
pub fn content_disposition(name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| if c.is_ascii() { c } else { '_' })
        .collect();
    let mut encoded = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
mod tests {
    use super::sanitize_file_name;

    #[test]
    fn unsafe_parts_are_replaced() {
        assert_eq!(
            sanitize_file_name("Mein Lied.mp3").as_deref(),
            Some("Mein Lied.mp3")
        );
        assert_eq!(
            sanitize_file_name("a/b\\c.mp3").as_deref(),
            Some("a_b_c.mp3")
        );
        assert_eq!(
            sanitize_file_name("..hidden.mp3").as_deref(),
            Some("hidden.mp3")
        );
        assert_eq!(
            sanitize_file_name("a\"b\r\n.mp3").as_deref(),
            Some("a_b__.mp3")
        );
        assert_eq!(sanitize_file_name("..."), None);
        assert_eq!(sanitize_file_name("  "), None);
    }
}

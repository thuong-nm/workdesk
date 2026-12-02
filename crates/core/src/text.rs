//! Text helpers shared by search and name matching.

use unicode_normalization::UnicodeNormalization;

/// Folds text for searching: lowercase, Vietnamese/Latin accents removed, `đ` → `d`.
/// "Đặng Thuỳ Trâm" and "dang thuy tram" fold to the same string.
pub fn fold(s: &str) -> String {
    s.nfd()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .flat_map(|c| match c {
            'đ' | 'Đ' => 'd'.to_lowercase(),
            other => other.to_lowercase(),
        })
        .collect()
}

/// The key two names are compared by: trimmed, inner whitespace collapsed, lowercase (accents kept —
/// "Tâm" and "Tam" are different people).
pub fn name_key(s: &str) -> String {
    collapse_spaces(s).to_lowercase()
}

/// Trims and collapses runs of whitespace to one space.
pub fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_vietnamese() {
        assert_eq!(
            fold("Đặng Thuỳ Trâm ưỡn ẹo ở Huế"),
            "dang thuy tram uon eo o hue"
        );
        assert_eq!(fold("ĐÀ NẴNG"), "da nang");
    }

    #[test]
    fn names_compare_case_insensitively() {
        assert_eq!(name_key("  Waiting   Confirm "), "waiting confirm");
        assert_eq!(name_key("TÂM"), name_key("tâm"));
        assert_ne!(name_key("Tâm"), name_key("Tam"));
    }
}

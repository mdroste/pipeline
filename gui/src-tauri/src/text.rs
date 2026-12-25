//! Cutting text at a byte limit without splitting a character.

/// As much of the start of `text` as fits in `limit` bytes.
pub(crate) fn prefix(text: &str, limit: usize) -> &str {
    &text[..text.floor_char_boundary(limit)]
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_character_is_kept_whole_or_left_out() {
        let text = "aé界";
        for (limit, kept) in [
            (0, ""),
            (1, "a"),
            (2, "a"),
            (3, "aé"),
            (5, "aé"),
            (6, "aé界"),
            (99, "aé界"),
        ] {
            assert_eq!(super::prefix(text, limit), kept, "{limit}");
        }
    }
}

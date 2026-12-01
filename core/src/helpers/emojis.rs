//! Whether a text is one emoji, as a reaction is, see
//! `docs/design/reactions.md`.

/// The emoji as it is kept, when the text is exactly one emoji, a skin
/// tone included: "❤" is kept as "❤️", so the two count as one.
pub fn one_as_kept(text: &str) -> Option<&'static str> {
    emojis::get(text).map(emojis::Emoji::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emojis_one_as_kept() {
        assert_eq!(one_as_kept("😂"), Some("😂"));
        assert_eq!(one_as_kept("❤️"), Some("❤️"));
        assert_eq!(one_as_kept("❤"), Some("❤️"));
        assert_eq!(one_as_kept("👍🏽"), Some("👍🏽"));
        assert_eq!(one_as_kept("🇺🇸"), Some("🇺🇸"));
        assert_eq!(one_as_kept("👨‍👩‍👧"), Some("👨‍👩‍👧"));
    }

    #[test]
    fn emojis_one_as_kept_refuses_text_and_several() {
        assert_eq!(one_as_kept(""), None);
        assert_eq!(one_as_kept("a"), None);
        assert_eq!(one_as_kept("😂😂"), None);
        assert_eq!(one_as_kept(" 😂"), None);
        assert_eq!(one_as_kept("😂 nice"), None);
    }
}

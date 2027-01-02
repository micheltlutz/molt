//! The tag sets the renderer branches on.
//!
//! A browser compares tag names without regard to ASCII case, and a tag is written as the
//! caller spelled it. The raw-text lookup therefore ignores case: `<NOSCRIPT>` is as much raw
//! text as `<noscript>`, and a writer that missed it escaped for the wrong context.
//! [`is_void`] and [`is_whitespace_sensitive`] match lower case only: a tag they miss is
//! written with the wrong shape (`<IMG></IMG>`), which nobody can use to write markup.

/// Elements that have no closing tag. Content and children on one of these are dropped.
///
/// The 13 void elements of HTML, in alphabetical order. [`is_void`] scans it and does not need
/// the order; code outside the crate that searches the slice may.
///
/// A slice, not an array, so the length is not part of the type: adding a tag is not a
/// semver break.
pub const VOID_TAGS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

/// Elements whose text content is significant, so pretty printing must not indent inside them.
pub const WHITESPACE_SENSITIVE_TAGS: &[&str] = &["pre", "code", "textarea"];

/// Elements whose content the HTML parser reads as text rather than as markup.
///
/// Inside one of these, the first `</tag>` ends the element no matter where it appears:
/// inside a quoted attribute value of a descendant, or inside what was meant as a comment.
/// `noscript` is on the list because browsers parse it as raw text whenever scripting is
/// enabled, which is the case that matters (a tracking `<img>` in `<noscript>` is common).
/// `textarea` and `title` are *escapable* raw text: character references are decoded in
/// them, but tags are not read, so they end the same way.
const RAW_TEXT_TAGS: [&str; 10] = [
    "iframe",
    "noembed",
    "noframes",
    "noscript",
    "plaintext",
    "script",
    "style",
    "textarea",
    "title",
    "xmp",
];

/// Whether the parser reads the content of `tag` as raw text or escapable raw text.
///
/// ASCII case is ignored, as a browser ignores it in a tag name.
pub(crate) fn is_raw_text(tag: &str) -> bool {
    RAW_TEXT_TAGS
        .iter()
        .any(|name| name.eq_ignore_ascii_case(tag))
}

/// Whether `tag` is safe to write between `<` and `>`.
///
/// Attribute names were already checked at write time; a tag name is written just as
/// verbatim, so `Element::new("img src=x onerror=alert(1)")` would otherwise inject an
/// attribute and `Element::new("div><script>…")` would inject an element. The accepted
/// shape is the HTML "tag name" production narrowed to ASCII: a letter, then letters,
/// digits, `-`, `_`, `.` or `:`. That admits custom elements (`my-card`) and prefixed names
/// (`svg:rect`), and nothing that can end a tag.
///
/// The renderer skips an element whose tag fails this check, children included.
///
/// # Examples
/// ```
/// use molt::core::tags::is_valid_tag_name;
/// assert!(is_valid_tag_name("div"));
/// assert!(is_valid_tag_name("my-card"));
/// assert!(!is_valid_tag_name("img src=x onerror=alert(1)"));
/// assert!(!is_valid_tag_name("div><script>"));
/// assert!(!is_valid_tag_name(""));
/// ```
#[must_use]
pub fn is_valid_tag_name(tag: &str) -> bool {
    let mut bytes = tag.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

/// Whether `tag` is a void element.
///
/// # Examples
/// ```
/// use molt::core::tags::is_void;
/// assert!(is_void("img"));
/// assert!(!is_void("div"));
/// ```
#[must_use]
pub fn is_void(tag: &str) -> bool {
    // A scan, not a binary search: `==` on `&str` rejects on the length before it reads a byte,
    // while each probe of a search has to order two strings. Measured in `performance.md`.
    VOID_TAGS.contains(&tag)
}

/// Whether `tag` renders its whitespace literally.
///
/// # Examples
/// ```
/// use molt::core::tags::is_whitespace_sensitive;
/// assert!(is_whitespace_sensitive("pre"));
/// assert!(!is_whitespace_sensitive("p"));
/// ```
#[must_use]
pub fn is_whitespace_sensitive(tag: &str) -> bool {
    WHITESPACE_SENSITIVE_TAGS.contains(&tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_void_set_is_the_html_void_elements() {
        for tag in [
            "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source",
            "track", "wbr",
        ] {
            assert!(is_void(tag), "{tag} should be void");
        }
        for tag in ["div", "p", "span", "table", "section"] {
            assert!(!is_void(tag), "{tag} should not be void");
        }
    }

    #[test]
    fn the_void_set_stays_in_alphabetical_order() {
        // `is_void` no longer depends on it, so nothing else would notice; the slice is public
        // and was documented as sorted.
        assert!(VOID_TAGS.is_sorted());
    }

    #[test]
    fn the_raw_text_set_is_what_the_parser_reads_as_text() {
        for tag in [
            "iframe",
            "noembed",
            "noframes",
            "noscript",
            "plaintext",
            "script",
            "style",
            "textarea",
            "title",
            "xmp",
        ] {
            assert!(is_raw_text(tag), "{tag}");
            assert!(
                is_raw_text(&tag.to_ascii_uppercase()),
                "{tag} in upper case"
            );
            assert!(!is_void(tag), "{tag} must not also be void");
        }
        for tag in ["div", "template", "select", "svg", "titles", "pre", ""] {
            assert!(!is_raw_text(tag), "{tag:?}");
        }
    }

    #[test]
    fn only_pre_code_and_textarea_are_whitespace_sensitive() {
        assert!(is_whitespace_sensitive("pre"));
        assert!(is_whitespace_sensitive("code"));
        assert!(is_whitespace_sensitive("textarea"));
        assert!(!is_whitespace_sensitive("div"));
    }
}

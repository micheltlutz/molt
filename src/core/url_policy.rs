//! Script-URL check for attributes the browser navigates to or fetches.
//!
//! The check runs when the attribute is written, on the value that will appear in the
//! HTML — including values stored with [`Attribute::raw`](crate::core::Attribute::raw).
//! A browser decodes character references before it reads the scheme, so the policy does
//! the same once. [`Attribute::new`](crate::core::Attribute::new) has already escaped
//! `&`, which turns `javascript&#58;` into `javascript&amp;#58;`; that form is not a
//! script URL and is left alone.

const URL_ATTRIBUTES: &[&str] = &[
    "href",
    "src",
    "action",
    "formaction",
    "poster",
    "cite",
    "background",
    "xlink:href",
    "data",
    "ping",
    "manifest",
    "longdesc",
];

/// `srcset` is a URL attribute too, but its value is a comma-separated list of
/// `url descriptor` candidates, so it is checked one candidate at a time. `imagesrcset` is the
/// same list on a `<link rel="preload">`.
const SRCSET_ATTRIBUTES: &[&str] = &["srcset", "imagesrcset"];

/// `srcdoc` is not a URL: it is a whole HTML document the browser runs inside the `<iframe>`,
/// scripts included, with the parent's origin unless the frame is sandboxed. It is blocked
/// for any non-empty value unless the caller opts in with
/// [`Attribute::trusted_url`](crate::core::Attribute::trusted_url).
const SRCDOC: &str = "srcdoc";

const BLOCKED_SCHEMES: &[&str] = &["javascript:", "vbscript:", "data:text/html"];

/// Elements that load their `src`/`data` as a *document*, with a script-running origin of
/// their own. A `data:` URL is harmless as an `<img>` source (images do not run script, SVG
/// included) and a way to run script as any of these.
const EMBEDDING_TAGS: &[&str] = &["iframe", "frame", "embed", "object"];

/// The `data:` media types an embedding element may still load: raster images.
///
/// This list allows, so it is matched against the whole media type, never as a prefix:
/// `image/png+xml` is not `image/png`, and a subtype that ends in `+xml` names an XML
/// document.
const RASTER_MEDIA_TYPES: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/avif",
    "image/bmp",
];

/// The attributes of an SVG animation element that hold what it writes into its target.
///
/// `<a><animate attributeName="href" values="javascript:…">` makes the link navigate to the
/// value, as if it had been its `href`, and the same animation on a `<use>` makes it copy a
/// `data:` document into the page. The writer sees one attribute at a time and cannot tell
/// what `attributeName` says or which element is the target, so these are checked whatever
/// they animate: neither URL is a colour or a length.
const ANIMATION_VALUE_ATTRIBUTES: &[&str] = &["values", "to", "from", "by"];

/// Whether `url` is an absolute `http://` or `https://` URL.
///
/// What a sitemap `<loc>` and an RSS `<link>` must be: both specifications call for a full
/// URL, and a feed reader renders the link as something to click, so `javascript:` there is
/// as dangerous as in an `href`. The scheme is compared ASCII case-insensitively.
///
/// Strict on purpose: this is an *allow* list, so nothing before the scheme is tolerated. A
/// browser ignores leading whitespace when it reads a URL, but a feed reader or crawler that
/// does not would treat `"\thttps://…"` as a relative path, and the generators write the
/// value exactly as given.
///
/// # Examples
/// ```
/// use molt::core::url_policy::is_http_url;
/// assert!(is_http_url("https://example.com/a?b=1&c=2"));
/// assert!(is_http_url("HTTP://example.com"));
/// assert!(!is_http_url("javascript:alert(1)"));
/// assert!(!is_http_url("/relative/path"));
/// assert!(!is_http_url("ftp://example.com"));
/// assert!(!is_http_url("https:"));
/// assert!(!is_http_url(" https://example.com"));
/// assert!(!is_http_url("\thttps://example.com"));
/// ```
#[must_use]
pub fn is_http_url(url: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        url.len() > scheme.len()
            && url.is_char_boundary(scheme.len())
            && url[..scheme.len()].eq_ignore_ascii_case(scheme)
    })
}

/// The value written in place of a blocked URL.
pub const REPLACEMENT: &str = "#";

/// What to write for a blocked `key`: `#` for a URL, nothing for `srcdoc`, which is markup
/// and for which `#` would be shown as the frame's content.
#[must_use]
pub fn replacement_for(key: &str) -> &'static str {
    if eq_ignore_ascii_case(key, SRCDOC) {
        ""
    } else {
        REPLACEMENT
    }
}

/// Whether `value` would be replaced with [`REPLACEMENT`] when written as `key`.
///
/// `value` is the string stored on the attribute. Boolean attributes never reach this
/// function. A path with no `&` and no character at or below U+0020 is checked in place.
///
/// # Examples
/// ```
/// use molt::core::url_policy::is_blocked;
/// assert!(is_blocked("href", "javascript:alert(1)"));
/// assert!(is_blocked("HREF", "JaVaScRiPt:alert(1)"));
/// assert!(!is_blocked("href", "https://example.com/javascript:"));
/// assert!(!is_blocked("title", "javascript:fine"));
/// assert!(!is_blocked("href", "javascript&amp;#58;x"));
/// ```
#[must_use]
pub fn is_blocked(key: &str, value: &str) -> bool {
    is_blocked_in("", key, value)
}

/// As [`is_blocked`], for an attribute on the element `tag`.
///
/// The tag matters for three rules. On `iframe`, `frame`, `embed` and `object`, a `src` or
/// `data` that starts with `data:` is blocked unless its media type is exactly a raster
/// image. Those elements load a document, and `data:image/svg+xml`,
/// `data:application/xhtml+xml` and the like run script in it. The same URL on an `<img>` is
/// inert and is left alone. On an SVG `<use>`, an `href` or `xlink:href` that starts with
/// `data:` is blocked whatever its media type: `<use>` copies the element the URL names into
/// the page, with its handlers and links. And on an SVG animation element (`animate`, `set`
/// and the other `animate…` tags), `values`, `to`, `from` and `by` are blocked when any
/// `;`-separated item is a script URL or a `data:` URL that is not a raster image, because
/// `attributeName="href"` makes each of them the `href` of the target: what a link navigates
/// to and what a `<use>` copies.
///
/// # Examples
/// ```
/// use molt::core::url_policy::is_blocked_in;
/// assert!(is_blocked_in("iframe", "src", "data:image/svg+xml,<svg onload=alert(1)>"));
/// assert!(!is_blocked_in("img", "src", "data:image/svg+xml;base64,PHN2Zz4="));
/// assert!(!is_blocked_in("iframe", "src", "data:image/png;base64,AAAA"));
/// assert!(is_blocked_in("iframe", "src", "data:image/png+xml,<svg/>"));
/// assert!(is_blocked_in("iframe", "srcdoc", "<script>alert(1)</script>"));
/// assert!(is_blocked_in("use", "href", "data:image/svg+xml;base64,PHN2Zz4=#icon"));
/// assert!(!is_blocked_in("use", "href", "/sprite.svg#icon"));
/// assert!(is_blocked_in("animate", "values", "#a;javascript:alert(1)"));
/// assert!(is_blocked_in("set", "to", "data:image/svg+xml;base64,PHN2Zz4=#icon"));
/// assert!(!is_blocked_in("set", "to", "data:image/png;base64,iVBORw0KGgo="));
/// assert!(!is_blocked_in("animate", "values", "0;1;0"));
/// ```
#[must_use]
pub fn is_blocked_in(tag: &str, key: &str, value: &str) -> bool {
    if eq_ignore_ascii_case(key, SRCDOC) {
        return !value.is_empty();
    }
    if SRCSET_ATTRIBUTES
        .iter()
        .any(|name| eq_ignore_ascii_case(key, name))
    {
        return any_candidate_is_script_url(value);
    }
    if !is_url_attribute(key) {
        return is_animation_value(tag, key) && any_value_is_unsafe_as_an_href(value);
    }
    if value.bytes().any(|byte| byte == b'&' || byte <= b' ') {
        let normalized = normalize(value);
        return has_blocked_scheme(&normalized) || blocked_for_embedding(tag, key, &normalized);
    }
    has_blocked_scheme(value) || blocked_for_embedding(tag, key, value)
}

/// Whether any candidate of a `srcset`, which is a list split at `,`, is a script URL.
///
/// Decoded first and split second, which is the order a browser works in: `&#44` is the
/// comma that starts the next candidate. Normalising also drops the whitespace before each
/// item, and what follows the URL (a `srcset` descriptor) does not matter to a prefix test.
fn any_candidate_is_script_url(value: &str) -> bool {
    normalize(value).split(',').any(has_blocked_scheme)
}

/// Whether any value of an SVG animation, which is a list split at `;`, is a URL its target
/// must not get as an `href`: a script URL, which a link would navigate to, or a `data:`
/// document, which a `<use>` would copy into the page.
///
/// Decoded first and split second, as for a `srcset`. A `data:` URL holds a `;` of its own
/// before `base64`; the item that split leaves still starts with the scheme and the whole
/// media type, which is all that is compared.
fn any_value_is_unsafe_as_an_href(value: &str) -> bool {
    normalize(value)
        .split(';')
        .any(|item| has_blocked_scheme(item) || is_data_document(item))
}

/// Whether `key` on `tag` is one of the values an SVG animation writes into its target.
fn is_animation_value(tag: &str, key: &str) -> bool {
    if !ANIMATION_VALUE_ATTRIBUTES
        .iter()
        .any(|name| eq_ignore_ascii_case(key, name))
    {
        return false;
    }
    // `svg:animate` is the same element in a page served as XML.
    let local = tag.rsplit(':').next().unwrap_or(tag);
    eq_ignore_ascii_case(local, "set") || starts_with_ignore_case(local, "animate")
}

/// A `data:` document loaded by an element that runs documents, and not a raster image; or
/// any `data:` URL where an SVG `<use>` would copy what it names into the page.
fn blocked_for_embedding(tag: &str, key: &str, normalized: &str) -> bool {
    // The scheme first: almost no URL is a `data:` URL, and this answers before the tag is
    // compared with anything.
    if !starts_with_ignore_case(normalized, "data:") {
        return false;
    }
    if is_use_reference(tag, key) {
        return true;
    }
    let embeds = EMBEDDING_TAGS
        .iter()
        .any(|name| eq_ignore_ascii_case(tag, name))
        && (eq_ignore_ascii_case(key, "src") || eq_ignore_ascii_case(key, "data"));
    embeds && is_data_document(normalized)
}

/// Whether `normalized` is a `data:` URL of anything but a raster image: a document, to an
/// element that loads one.
fn is_data_document(normalized: &str) -> bool {
    if !starts_with_ignore_case(normalized, "data:") {
        return false;
    }
    // The media type ends at the first `;` (a parameter) or `,` (the data).
    let after_scheme = &normalized["data:".len()..];
    let media_type = after_scheme
        .split([';', ','])
        .next()
        .unwrap_or(after_scheme);
    !RASTER_MEDIA_TYPES
        .iter()
        .any(|allowed| eq_ignore_ascii_case(media_type, allowed))
}

/// Whether `key` on `tag` is what an SVG `<use>` refers to.
///
/// The element it names is cloned into the page's own tree, so a `data:` document there is
/// markup of the page: an `onerror` in it is a handler of the page. Chromium stopped loading
/// `data:` in `<use>` for that reason; an engine that still does is who this is for.
fn is_use_reference(tag: &str, key: &str) -> bool {
    // `svg:use` is the same element in a page served as XML.
    let local = tag.rsplit(':').next().unwrap_or(tag);
    eq_ignore_ascii_case(local, "use")
        && (eq_ignore_ascii_case(key, "href") || eq_ignore_ascii_case(key, "xlink:href"))
}

fn starts_with_ignore_case(value: &str, prefix: &str) -> bool {
    value.len() >= prefix.len()
        && value.is_char_boundary(prefix.len())
        && value[..prefix.len()].eq_ignore_ascii_case(prefix)
}

fn is_url_attribute(key: &str) -> bool {
    URL_ATTRIBUTES
        .iter()
        .any(|name| eq_ignore_ascii_case(key, name))
}

fn eq_ignore_ascii_case(left: &str, right: &str) -> bool {
    left.len() == right.len()
        && left
            .bytes()
            .zip(right.bytes())
            .all(|(got, expected)| got.eq_ignore_ascii_case(&expected))
}

fn has_blocked_scheme(value: &str) -> bool {
    BLOCKED_SCHEMES.iter().any(|scheme| {
        let mut chars = value.chars();
        scheme.chars().all(|expected| {
            chars
                .next()
                .is_some_and(|got| got.eq_ignore_ascii_case(&expected))
        })
    })
}

/// One decode pass, then drop every scalar at or below U+0020.
///
/// Named references are case-sensitive and require `;`. Numeric references accept an
/// optional `;`, matching what browsers do. The result is not decoded again, so
/// `&amp;` stays `&amp;` rather than becoming `&`.
///
/// Only the named references this module's comparisons can turn on are decoded; see
/// [`named_reference`]. Any other is left as written, which the block list never matches
/// and the raster allow list never accepts.
fn normalize(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(first) = rest.chars().next() {
        if first == '&' {
            if let Some((decoded, consumed)) = decode_reference(rest) {
                push_visible(&mut out, decoded);
                rest = &rest[consumed..];
                continue;
            }
        }
        push_visible(&mut out, first);
        rest = &rest[first.len_utf8()..];
    }
    out
}

fn push_visible(out: &mut String, scalar: char) {
    if scalar > '\u{20}' {
        out.push(scalar);
    }
}

/// `value` starts at `&`. Returns the decoded scalar and the number of bytes consumed,
/// including the `&`.
fn decode_reference(value: &str) -> Option<(char, usize)> {
    let after = value.get(1..)?;
    if let Some((scalar, used)) = numeric_reference(after) {
        return Some((scalar, 1 + used));
    }
    named_reference(after).map(|(scalar, used)| (scalar, 1 + used))
}

fn numeric_reference(after: &str) -> Option<(char, usize)> {
    let bytes = after.as_bytes();
    if bytes.first().copied() != Some(b'#') {
        return None;
    }
    let mut index = 1;
    let hex = matches!(bytes.get(index).copied(), Some(b'x' | b'X'));
    if hex {
        index += 1;
    }
    let digits_start = index;
    let radix: u32 = if hex { 16 } else { 10 };
    let mut code: u32 = 0;
    while index < bytes.len() {
        let digit = match bytes[index] {
            byte @ b'0'..=b'9' => u32::from(byte - b'0'),
            byte @ b'a'..=b'f' if hex => u32::from(byte - b'a' + 10),
            byte @ b'A'..=b'F' if hex => u32::from(byte - b'A' + 10),
            _ => break,
        };
        code = code.wrapping_mul(radix).wrapping_add(digit).min(0x11_0000);
        index += 1;
    }
    if index == digits_start {
        return None;
    }
    if bytes.get(index).copied() == Some(b';') {
        index += 1;
    }
    Some((char::from_u32(code).unwrap_or('\u{FFFD}'), index))
}

/// The named references that matter here, which is every one that decodes to a character the
/// policy compares or splits at.
///
/// The blocked prefixes are letters, `:` and `/`, and the one named reference that gives
/// ASCII letters is `&fjlig;` (`fj`), which none of them contains. A browser also removes
/// tabs and newlines from a URL. Lists are split at `,` and `;`, which
/// is also where a `data:` media type ends.
fn named_reference(after: &str) -> Option<(char, usize)> {
    let end = after
        .char_indices()
        .nth(8)
        .map_or(after.len(), |(index, _)| index);
    let window = &after[..end];
    let semi = window.find(';')?;
    let scalar = match &window[..semi] {
        "colon" => ':',
        "sol" => '/',
        "comma" => ',',
        "semi" => ';',
        "Tab" => '\t',
        "NewLine" => '\n',
        _ => return None,
    };
    Some((scalar, semi + 1))
}

#[cfg(test)]
mod tests {
    use crate::core::Element;
    use crate::core::Render;
    use crate::elements::{a, div, embed, iframe, img};

    #[test]
    fn data_documents_are_blocked_where_they_run_and_allowed_where_they_do_not() {
        let svg = "data:image/svg+xml,<svg onload=alert(1)>";
        let xhtml = "data:application/xhtml+xml,<script>alert(1)</script>";
        assert_eq!(
            iframe().attr("src", svg).render(),
            r##"<iframe src="#"></iframe>"##
        );
        assert_eq!(
            iframe().attr("src", xhtml).render(),
            r##"<iframe src="#"></iframe>"##
        );
        assert_eq!(embed().attr("src", svg).render(), r##"<embed src="#">"##);
        assert_eq!(
            Element::new("object").attr("data", svg).render(),
            r##"<object data="#"></object>"##
        );
        // Obfuscation does not change what the browser parses.
        assert_eq!(
            iframe().attr("src", "  DATA:image/svg+xml,x").render(),
            r##"<iframe src="#"></iframe>"##
        );
        // A raster image is not a document, in any embedding element.
        let png = "data:image/png;base64,AAAA";
        assert_eq!(
            iframe().attr("src", png).render(),
            format!(r#"<iframe src="{png}"></iframe>"#)
        );
        // And the same SVG is inert as an image source.
        let inline = "data:image/svg+xml;base64,PHN2Zz4=";
        assert_eq!(
            img().attr("src", inline).render(),
            format!(r#"<img src="{inline}">"#)
        );
        assert_eq!(
            a().attr("href", "/page").render(),
            r#"<a href="/page"></a>"#
        );
    }

    #[test]
    fn srcdoc_is_blocked_unless_it_is_opted_into() {
        let page = "<script>alert(1)</script>";
        assert_eq!(
            iframe().attr("srcdoc", page).render(),
            r#"<iframe srcdoc=""></iframe>"#
        );
        assert_eq!(
            iframe().attr("SRCDOC", page).render(),
            r#"<iframe SRCDOC=""></iframe>"#
        );
        assert_eq!(
            iframe().trusted_url("srcdoc", "<p>hi</p>").render(),
            r#"<iframe srcdoc="<p>hi</p>"></iframe>"#
        );
        assert_eq!(
            iframe().attr("srcdoc", "").render(),
            r#"<iframe srcdoc=""></iframe>"#
        );
    }

    #[test]
    fn srcset_is_checked_one_candidate_at_a_time() {
        assert_eq!(
            img()
                .attr("srcset", "/a.png 1x, javascript:alert(1) 2x")
                .render(),
            r##"<img srcset="#">"##
        );
        assert_eq!(
            img().attr("srcset", "/a.png 1x, /b.png 2x").render(),
            r#"<img srcset="/a.png 1x, /b.png 2x">"#
        );
        // A URL that merely contains the word is not a script URL.
        assert_eq!(
            img().attr("srcset", "/javascript:/a.png 1x").render(),
            r#"<img srcset="/javascript:/a.png 1x">"#
        );
    }

    #[test]
    fn the_other_navigating_attributes_are_covered() {
        for key in ["ping", "manifest", "longdesc"] {
            assert_eq!(
                div().attr(key, "javascript:alert(1)").render(),
                format!(r##"<div {key}="#"></div>"##),
                "{key}"
            );
        }
        assert_eq!(
            div().attr("ping", "https://e.com/p").render(),
            r#"<div ping="https://e.com/p"></div>"#
        );
    }

    use crate::core::Attribute;

    fn tag(name: &str, attribute: &Attribute) -> String {
        let mut out = format!("<{name}");
        attribute.write_into(&mut out);
        out.push_str("></");
        out.push_str(name);
        out.push('>');
        out
    }

    #[test]
    fn script_urls_are_neutralised() {
        for url in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            " javascript:x",
            "java\tscript:x",
            "java\nscript:x",
            "\u{0001}javascript:x",
            "vbscript:msgbox",
            "data:text/html,<b>x</b>",
        ] {
            assert_eq!(
                tag("a", &Attribute::new("href", url)),
                r##"<a href="#"></a>"##,
                "{url:?}"
            );
        }
    }

    #[test]
    fn other_urls_and_attributes_are_untouched() {
        assert_eq!(
            tag(
                "a",
                &Attribute::new("href", "https://example.org/javascript:")
            ),
            r#"<a href="https://example.org/javascript:"></a>"#
        );
        assert_eq!(
            tag("img", &Attribute::new("src", "data:image/png;base64,AAA")),
            r#"<img src="data:image/png;base64,AAA"></img>"#
        );
        assert_eq!(
            tag("div", &Attribute::new("title", "javascript:fine")),
            r#"<div title="javascript:fine"></div>"#
        );
        assert_eq!(
            tag("form", &Attribute::new("ACTION", "javascript:x")),
            r##"<form ACTION="#"></form>"##
        );
        assert_eq!(
            tag("button", &Attribute::boolean("formaction")),
            "<button formaction></button>"
        );
        assert_eq!(
            tag("div", &Attribute::new("data-href", "javascript:x")),
            r#"<div data-href="javascript:x"></div>"#
        );
    }

    #[test]
    fn trusted_urls_render_as_given() {
        assert_eq!(
            tag("a", &Attribute::trusted_url("href", "javascript:print()")),
            r#"<a href="javascript:print()"></a>"#
        );
        assert_eq!(
            tag("a", &Attribute::trusted_url("href", "javascript:x")),
            r#"<a href="javascript:x"></a>"#
        );
    }

    #[test]
    fn character_references_cannot_spell_a_script_url() {
        for url in [
            "javascript&#58;alert(1)",
            "javascript&#x3A;x",
            "javascript&#X3a;x",
            "javascript&#0058;x",
            "javascript&#58x",
            "javascript&colon;x",
            "java&Tab;script:x",
            "java&NewLine;script:x",
            "&#x6A;avascript:x",
            "&#106;avascript:x",
            "java&#9;script:x",
            "vbscript&#58;x",
        ] {
            assert_eq!(
                tag("a", &Attribute::raw("href", url)),
                r##"<a href="#"></a>"##,
                "{url:?}"
            );
        }
    }

    #[test]
    fn character_references_in_safe_urls_are_kept() {
        assert_eq!(
            tag("a", &Attribute::new("href", "javascript&#58;x")),
            r#"<a href="javascript&amp;#58;x"></a>"#
        );
        assert_eq!(
            tag("a", &Attribute::raw("href", "/search?q=a&amp;b=&#58;")),
            r#"<a href="/search?q=a&amp;b=&#58;"></a>"#
        );
        assert_eq!(
            tag("a", &Attribute::raw("href", "java&COLON;x")),
            r#"<a href="java&COLON;x"></a>"#
        );
    }

    /// `/` has a name too, and `data:text/html` is the one blocked prefix with a `/` in it.
    #[test]
    fn a_named_slash_cannot_spell_a_data_document() {
        for url in [
            "data:text&sol;html,<script>alert(1)</script>",
            "data&colon;text&sol;html,x",
            "DATA:TEXT&sol;HTML,x",
            "data:text&#47;html,x",
        ] {
            assert_eq!(
                tag("a", &Attribute::raw("href", url)),
                r##"<a href="#"></a>"##,
                "{url:?}"
            );
        }
        // `Attribute::new` escapes the `&`, and the browser then reads no `/` there.
        assert_eq!(
            tag("a", &Attribute::new("href", "data:text&sol;html,x")),
            r#"<a href="data:text&amp;sol;html,x"></a>"#
        );
    }

    /// The raster list *allows*, so it has to match the whole media type. As a prefix it let
    /// `image/png+xml` through, and a subtype that ends in `+xml` names an XML document.
    #[test]
    fn an_embedded_data_url_passes_only_as_exactly_a_raster_type() {
        for url in [
            "data:image/png+xml,<svg xmlns=http://www.w3.org/2000/svg onload=alert(1)>",
            "data:image/pngx,AAAA",
            "data:image/gif+xml;base64,AAAA",
            "data:image/jpegxl;base64,AAAA",
            "data:IMAGE/PNG+XML,x",
        ] {
            assert_eq!(
                iframe().attr("src", url).render(),
                r##"<iframe src="#"></iframe>"##,
                "{url:?}"
            );
        }
        // A reference the policy does not decode is not a raster type either.
        for url in ["data:image/png&plus;xml,x", "data:image/png&#43;xml,x"] {
            assert_eq!(
                Element::new("object")
                    .add_attribute(Attribute::raw("data", url))
                    .render(),
                r##"<object data="#"></object>"##,
                "{url:?}"
            );
        }
        for url in [
            "data:image/png;base64,AAAA",
            "data:IMAGE/PNG,AAAA",
            "data:image/jpeg;charset=x;base64,AAAA",
            " data:image/webp ;base64,AAAA",
            "data:image/gif",
        ] {
            assert_eq!(
                iframe().attr("src", url).render(),
                format!(r#"<iframe src="{url}"></iframe>"#),
                "{url:?}"
            );
        }
        assert_eq!(
            Element::new("embed")
                .add_attribute(Attribute::raw(
                    "src",
                    "data:image&sol;png&semi;base64&comma;AAAA"
                ))
                .render(),
            r#"<embed src="data:image&sol;png&semi;base64&comma;AAAA">"#,
            "the references a browser decodes into the type are decoded here too"
        );
    }

    /// An element named `name` with one attribute, rendered: the rules that depend on the tag
    /// are asked when the element writes its attributes.
    fn on(name: &str, attribute: Attribute) -> String {
        Element::new(name.to_string())
            .add_attribute(attribute)
            .render()
    }

    /// `<use>` copies the element its URL names into the page itself, handlers and links
    /// included, so a `data:` document there is markup nobody escaped. Nothing a `<use>` can
    /// show is a raster image, so no media type passes.
    #[test]
    fn an_svg_use_cannot_copy_a_data_document_into_the_page() {
        let document = "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' id='x'>\
                        <image href='1' onerror='alert(1)'/></svg>#x";
        for name in ["use", "USE", "svg:use"] {
            for key in ["href", "xlink:href", "XLINK:HREF"] {
                for url in [
                    document,
                    " DATA:image/svg+xml;base64,PHN2Zz4=#x",
                    "data:image/png;base64,AAAA",
                    "data:,x",
                ] {
                    assert_eq!(
                        on(name, Attribute::new(key, url)),
                        format!(r##"<{name} {key}="#"></{name}>"##),
                        "{name} {key} {url:?}"
                    );
                }
            }
        }
        // A character reference cannot spell the scheme past the check.
        assert_eq!(
            on(
                "use",
                Attribute::raw("href", "da&#116;a&colon;image/svg+xml,x")
            ),
            r##"<use href="#"></use>"##
        );
        // What a sprite really uses is left as it is, and so is the same URL where it is an
        // image and runs nothing.
        for url in ["#icon", "/sprite.svg#icon", "https://cdn.example/s.svg#i"] {
            assert_eq!(
                on("use", Attribute::new("href", url)),
                format!(r#"<use href="{url}"></use>"#)
            );
        }
        assert_eq!(
            on(
                "image",
                Attribute::new("href", "data:image/svg+xml;base64,PHN2Zz4=")
            ),
            r#"<image href="data:image/svg+xml;base64,PHN2Zz4="></image>"#
        );
        assert_eq!(
            on("user", Attribute::new("href", "data:image/png;base64,AAAA")),
            r#"<user href="data:image/png;base64,AAAA"></user>"#,
            "only the element named use"
        );
    }

    /// `imagesrcset` is the `srcset` of a `<link rel="preload">`: the same list, read the
    /// same way.
    #[test]
    fn the_srcset_of_a_preload_link_is_checked_like_any_other() {
        for key in ["imagesrcset", "ImageSrcSet"] {
            assert_eq!(
                on(
                    "link",
                    Attribute::new(key, "/a.png 1x, javascript:alert(1) 2x")
                ),
                format!(r##"<link {key}="#">"##)
            );
            assert_eq!(
                on(
                    "link",
                    Attribute::raw(key, "/a.png 1x&#44javascript:alert(1) 2x")
                ),
                format!(r##"<link {key}="#">"##)
            );
        }
        assert_eq!(
            on(
                "link",
                Attribute::new("imagesrcset", "/a.png 1x, /b.png 2x")
            ),
            r#"<link imagesrcset="/a.png 1x, /b.png 2x">"#
        );
    }

    /// An SVG animation writes its values into the attribute `attributeName` names, and that
    /// can be the `href` of the link around it: the link then navigates to the value.
    #[test]
    fn an_svg_animation_cannot_carry_a_script_url_into_an_href() {
        for name in [
            "animate",
            "set",
            "ANIMATE",
            "animateTransform",
            "svg:animate",
        ] {
            for key in ["values", "to", "from", "by", "VALUES"] {
                let element = Element::new(name)
                    .attr("attributeName", "href")
                    .attr(key, "javascript:alert(1)");
                assert_eq!(
                    element.render(),
                    format!(r##"<{name} attributeName="href" {key}="#"></{name}>"##)
                );
            }
        }
        // Any item of the list, however the `;` before it is spelled.
        for values in [
            "https://example.org/;javascript:alert(1)",
            "#a; java\tscript:alert(1)",
            "#a&#59javascript:alert(1)",
            "#a&semi;javascript&colon;alert(1)",
        ] {
            assert_eq!(
                Element::new("animate")
                    .add_attribute(Attribute::raw("values", values))
                    .render(),
                r##"<animate values="#"></animate>"##,
                "{values:?}"
            );
        }
        // What an animation is for is untouched, and so are the same names elsewhere.
        assert_eq!(
            Element::new("animate")
                .attr("attributeName", "opacity")
                .attr("values", "0;1;0")
                .attr("from", "#fff")
                .render(),
            r##"<animate attributeName="opacity" values="0;1;0" from="#fff"></animate>"##
        );
        assert_eq!(
            Element::new("router-link")
                .attr("to", "javascript:x")
                .render(),
            r#"<router-link to="javascript:x"></router-link>"#
        );
    }

    /// The other way into the `href` of a `<use>`: an animation writes its value there, so a
    /// `data:` document in one is the document the `<use>` copies into the page.
    #[test]
    fn an_svg_animation_cannot_carry_a_data_document_into_an_href() {
        let document = "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' id='x'>\
                        <image href='1' onerror='alert(1)'/></svg>#x";
        for name in ["set", "animate", "ANIMATE", "svg:set"] {
            for key in ["to", "from", "by", "values", "TO"] {
                for url in [
                    document,
                    " DATA:text/html,<script>alert(1)</script>",
                    "data:,x",
                ] {
                    let element = Element::new(name)
                        .attr("attributeName", "href")
                        .attr(key, url);
                    assert_eq!(
                        element.render(),
                        format!(r##"<{name} attributeName="href" {key}="#"></{name}>"##),
                        "{name} {key} {url:?}"
                    );
                }
            }
        }
        // Any item of the list, however the scheme and the `;` before it are spelled.
        for values in [
            "#a;data:image/svg+xml,x",
            "#a&#59da&#116;a&colon;image/svg+xml,x",
            "#a; data:application/xhtml+xml,x",
        ] {
            assert_eq!(
                on("animate", Attribute::raw("values", values)),
                r##"<animate values="#"></animate>"##,
                "{values:?}"
            );
        }
        // A raster image is what an animated `<image href>` changes to, and runs nothing.
        let png = "data:image/png;base64,iVBORw0KGgo=";
        assert_eq!(
            on("set", Attribute::new("to", png)),
            format!(r#"<set to="{png}"></set>"#)
        );
        // The same names on another element are another attribute.
        assert_eq!(
            on("router-link", Attribute::new("to", "data:text/plain,x")),
            r#"<router-link to="data:text/plain,x"></router-link>"#
        );
        // And the caller who wrote the URL can say so.
        assert_eq!(
            on("set", Attribute::trusted_url("to", "data:image/svg+xml,x")),
            r#"<set to="data:image/svg+xml,x"></set>"#
        );
    }

    /// A browser decodes the value and then splits it, so `&#44` is the comma that starts the
    /// next candidate.
    #[test]
    fn a_srcset_is_decoded_before_it_is_split() {
        for srcset in [
            "/a.png 1x&#44javascript:alert(1) 2x",
            "/a.png 1x&comma; javascript:alert(1) 2x",
        ] {
            assert_eq!(
                tag("img", &Attribute::raw("srcset", srcset)),
                r##"<img srcset="#"></img>"##,
                "{srcset:?}"
            );
        }
        assert_eq!(
            tag(
                "img",
                &Attribute::raw("srcset", "/a.png?x=1&amp;y=2 1x, /b.png 2x")
            ),
            r#"<img srcset="/a.png?x=1&amp;y=2 1x, /b.png 2x"></img>"#
        );
    }

    #[test]
    fn every_url_attribute_is_covered_and_its_name_is_kept() {
        for key in [
            "href",
            "src",
            "action",
            "formaction",
            "poster",
            "cite",
            "background",
            "xlink:href",
            "data",
        ] {
            let rendered = tag("a", &Attribute::new(key, "javascript:x"));
            assert_eq!(rendered, format!(r##"<a {key}="#"></a>"##), "{key}");
        }
    }

    #[test]
    fn a_name_that_could_escape_its_quotes_is_not_emitted() {
        for key in [
            "a\" onclick=\"x",
            "a'b",
            "a=b",
            "a<b",
            "a>b",
            "a/b",
            "a b",
            "a\nb",
            "a\u{007f}b",
            "",
        ] {
            let mut out = String::from("<div");
            Attribute::raw(key, "1").write_into(&mut out);
            Attribute::new("id", "ok").write_into(&mut out);
            out.push_str("></div>");
            assert_eq!(out, r#"<div id="ok"></div>"#, "{key:?}");
        }
    }
}

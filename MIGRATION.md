# Migrating from 2.0.2 to 2.1.0

2.1.0 adds a page-wide accessibility audit and fixes what a review of 2.0.2 found. No public
item was removed or changed. The four golden fixtures are unchanged, so a page that does none
of what the tables below name renders the same bytes as before.

One thing can ask for an edit. `use molt::prelude::*` now brings in `image_sized` and
`script_deferred`: if a helper of yours has one of those names and reaches the same module
through another glob import, the compiler answers `E0659` ("`image_sized` is ambiguous").
Import yours by name, or drop it for Molt's. A helper defined in the module that has the glob
import keeps winning, as before.

1. Bump the dependency: `molt-framework = "2.1"`.
2. Render and diff your pages and your feed. A difference is one of the rows below.
3. If a `Content-Security-Policy` of yours carries a hash from `Element::csp_hash` for a
   script or a style sheet whose source has Windows line endings, compute it again: the old
   one never matched.
4. If a build of yours spells its output directory through `..` (`site/../public`), look for a
   `.molt-output` in a directory Molt did not create, and delete it: 2.0.2 could leave one
   there, and with it `clean()` empties the directory, your files included.
5. Run your debug build, not only `--release`, where `debug_assert_accessible` is compiled
   away. It now stops on defects `audit` used to miss, with a message that starts
   `accessibility audit found`; the third table says which. If you told findings apart by the
   text of `A11yIssue::message`, use `A11yIssue::rule`: some sentences changed.

## Output changes (no edit needed)

| input | 2.0.2 | 2.1.0 |
| --- | --- | --- |
| `Element::new("use").attr("href", "data:image/svg+xml,…")`, or `xlink:href`, with any media type | written | `#` |
| `Element::new("set").attr("to", "data:image/svg+xml,…")`: a `data:` URL that is not a raster image in `values`, `to`, `from` or `by` of `<set>` or an `<animate…>` element | written | `#` |
| `link().attr("imagesrcset", "/a.png 1x, javascript:… 2x")` | written | `#` (as `srcset` already was) |
| `script().raw_text("a\r\nb").csp_hash()`: a CR LF or a lone CR in a `<script>` or `<style>` | the hash of the bytes with the CR; the browser hashes the text it parsed and refused the script | the hash of the text with `\n`, which is what the browser parsed |
| `RssGenerator::new(title, "https://example.com/", description)`: a channel link that ends in `/` | `<atom:link href="https://example.com//feed.xml" …>` | `<atom:link href="https://example.com/feed.xml" …>` |
| a channel link with no host (`https:///`) | `<atom:link href="https:////feed.xml" …>` | no `<atom:link>` |
| `SitemapUrl::new(loc).priority(-0.0)`: a negative zero | `<priority>-0.0</priority>` | `<priority>0.0</priority>` |
| `SeoBuilder::new(title, description)` on which `.image(…)` or `.url(…)` was not called; `open_graph`, `open_graph_article` or `twitter_card` given `""` for the image or the URL | `<meta property="og:image" content="">`, `<meta property="og:url" content="">`, `<meta name="twitter:image" content="">` | the tag is not written |
| `SeoBuilder` with `.image_size(…)` or `.image_alt(…)` and no `.image(…)` | `og:image:width`, `og:image:height`, `og:image:alt` and `twitter:image:alt`, after an `og:image` with an empty `content` | none of them: they describe an image, and there is none |

A `<use>` that refers to a fragment (`#icon`) or to a sprite file (`/sprite.svg#icon`) is
written as before, and so is an animation to a `data:image/png` (or `jpeg`, `gif`, `webp`,
`avif`, `bmp`). If you built the `data:` URL yourself, `trusted_url` writes it as given. If
your feed is not at `feed.xml` under the channel link, say where it is with
`RssGenerator::self_link`. The hash from `csp_hash` is for a `Content-Security-Policy`; for an
`integrity` attribute hash the bytes of the file as it is served. `open_graph`,
`open_graph_article`, `twitter_card` and `SeoBuilder::build` return one tag fewer for each
address left empty: code that counts the tags, or takes one by its position in the list,
should look for it by its `property` (Open Graph) or its `name` (Twitter) instead.

## `StaticSiteGenerator`: a directory reached through `..`

| situation | 2.0.2 | 2.1.0 |
| --- | --- | --- |
| the first write when the output directory is spelled through a component that does not exist yet (`site/../public`) and names a directory that has files in it | writes the file, creates `site`, and leaves `.molt-output` in `public` | writes the file, creates `site`, leaves no marker; `clean()` keeps answering `SsgError::UnsafeCleanTarget` |
| the same spelling of a directory that is missing or empty (`site/../fresh`) | marked | marked, as any first write |
| a spelling whose missing component is inside the directory itself (`fresh/x/..`) | writes the file, creates `fresh/x`, marks `fresh` | writes the file, creates `fresh/x`, leaves no marker: when the question is asked again `fresh` holds `x`. `clean()` answers `SsgError::UnsafeCleanTarget`; name the directory without the detour |

## `accessibility::audit`: what it reports

The five rules are the same. Their answers changed where they were wrong, and
`debug_assert_accessible` follows them. The new rules (page language and title, labels that
point at a field, broken id references, empty headings, a viewport that stops zoom, something
focusable that carries `aria-hidden`) are in `audit_document` only, so they cannot stop a
build that does not call it.

| tree | 2.0.2 | 2.1.0 |
| --- | --- | --- |
| `hidden_input("_csrf", token)`, `input type="submit"`, `type="reset"` | reported (no label) | not reported |
| an `<input>` inside a `<label>` | reported | not reported |
| an `<input>`, a `<button>` or a link whose only name is a `title` | reported | not reported |
| `a()` without `href` and without text | reported | not reported: it is not a link |
| `button().aria_attr("hidden", "true")` | reported | not reported: it is not announced |
| `br().child(img().attr("src", "/a.png"))`: a defect inside a void element, or under an unsafe tag name | reported | not reported: it is not written |
| `link_to("/").child(image("/logo.svg", ""))`, `button().child(span())`: content that is no text | not reported | reported: no accessible name |
| `link_to("/p").child(img().attr("src", "/p.jpg"))`: a link around an image with no `alt` | one issue, on the `<img>` | two, on the `<a>` and then on the `<img>` |
| `button().child(style().raw_text("…"))`: only the text of a `<style>`, a `<script>` or a `<template>` | not reported | reported |
| `button().aria_attr("label", "")`, an empty `aria-labelledby`, a blank `title` on an `<iframe>` | not reported | reported |
| `input().set_id("")`: an empty `id` | not reported | reported: it is no id |
| text only under `aria-hidden="true"` | not reported | reported |
| `input type="image"` with an `id` and no `alt`; `input type="button"` with an `id` and no `value` | not reported | reported |
| `Element::new("IMG")` without `alt`: a tag not in lower case | not looked at | reported |

A custom element (`<app-icon>`), a `<slot>`, a `Node::Raw` and an element with a `title`
inside a link or a button still count as its name: what the first three show cannot be read
from the tree. A link under `aria-hidden="true"` is accepted as before. To skip one rule,
filter on `A11yIssue::rule`.

---

# Migrating from 2.0.1 to 2.0.2

2.0.2 is a security release. No public item changed and no code needs an edit. What changes is
the output for the inputs below, each of which was unsafe, and where `StaticSiteGenerator`
leaves its marker and what its writes and copies refuse. The four golden fixtures are
unchanged, so a page that does none of this renders the same bytes as before.

1. Bump the dependency: `molt-framework = "2.0.2"`.
2. Render and diff your pages. A difference is one of the rows below.
3. If a `Content-Security-Policy` of yours carries a hash you took from `Element::csp_hash`,
   compute it again. For a `<script>` or `<style>` built from child nodes the bytes on the
   page can change (a comment child is no longer written), and the hash with them.
4. Delete `.molt-output` from any directory that 2.0.0 or 2.0.1 wrote into but did not
   create. Those versions left the marker on every write, 2.0.2 cannot tell such a marker
   from a true one, and with it `clean()` still empties the directory, your files included.
5. Run your site build once. If it writes into a directory that already had something in it
   and later calls `StaticSiteGenerator::clean`, read the second table.

## Output changes (no edit needed)

| input | 2.0.1 | 2.0.2 |
| --- | --- | --- |
| `Node::comment(…)` under `<script>`, `<style>`, `<noscript>`, `<iframe>`, `<textarea>`, `<title>`, `<xmp>`, `<noembed>` or `<noframes>` | `<!-- … -->`, which the browser reads as the element's text, so a `</noscript>` in it ended the element | not written |
| `attr("title", "</textarea>…")` on a descendant of `<textarea>` or `<title>` | `<` `>` left alone | `&lt;` `&gt;` (as under `<noscript>` since 1.0.0) |
| `Element::new("NOSCRIPT")`, `"Script"`, `"TextArea"`: a raw-text tag not in lower case | an ordinary element | raw text, as in lower case: the two rows above and the next apply |
| `iframe().self_closing(true)`, and the same on any raw-text tag | `<iframe>` (`<iframe />` with `with_xhtml_self_closing`), which leaves the element open | `<iframe></iframe>` |
| `Attribute::raw("href", "data:text&sol;html,…")` | written | `#` |
| `<iframe src="data:image/png+xml,…">`: a media type that only *starts* with a raster type (also on `frame`, `embed`, `object`) | written | `#` |
| `Attribute::raw("srcset", "/a.png 1x&#44javascript:… 2x")` | written | `#` |
| `values`, `to`, `from` or `by` with a `javascript:` item on `<animate>`, `<set>` and the other SVG animation elements | written | `#` |
| `script().child(…).csp_hash()` when a descendant has `<` or `>` in an attribute value | the hash of bytes the page did not carry, so the browser refused the script | the hash of what is written |
| `script().child(Node::comment(…)).csp_hash()` | the hash of the element with the comment in it, which is what the page had | the hash of the element without the comment, which is what the page has now (first row) |

A comment inside a `<script>` or `<style>` was never an HTML comment: the browser handed
`<!-- … -->` to the script or the style sheet as part of its text. If you want a note there,
write the language's own comment with `raw_text`.

## `StaticSiteGenerator`: where the marker is left, and what is refused

| situation | 2.0.1 | 2.0.2 |
| --- | --- | --- |
| the first write into a missing or empty output directory | leaves `.molt-output` | the same |
| a write into a directory that already had something in it (a file, a sub-directory, a `.DS_Store`) and no marker | leaves `.molt-output`, so a later `clean()` emptied the directory | writes the file and leaves no marker; `clean()` keeps answering `SsgError::UnsafeCleanTarget` |
| a path with a component named `.molt-output`, in any case, given to `write_file`, `generate`, `copy_asset` or `copy_asset_hashed` | written, and it was the marker | `SsgError::InvalidPath`, nothing written |
| `copy_dir` or `copy_dir_where` of a source that holds a `.molt-output` (a directory Molt built) | copied with the rest, so the destination was marked whatever it held | left behind; the destination is marked only if it was missing or empty |
| a `.molt-output` that is a directory or a symbolic link | taken by `clean()` for the marker | not the marker: `SsgError::UnsafeCleanTarget` |
| `copy_asset`, `copy_dir` or `copy_dir_where` when something already sits at the temporary name (`.<name>.molt-<pid>-<n>.tmp`) | copied through it; a symbolic link there was followed | `SsgError::Io`, nothing copied |
| `copy_dir(src, …)` when the output directory is inside `src` and does not exist yet | copied into itself | skipped, as when it exists |
| `copy_dir(&out, "backup")`: the directory the copy lands in is inside the source | copied into itself, one level deeper each time, until the path was too long | skipped |

The refusal of a taken temporary name also meets a file that a killed build left behind, when
the next build has the same process id (a container, usually): delete the file the error
names. `write_file` and `generate` already refused it.

A build that starts with `clean(true)` is not affected: that call creates the directory and
marks it. If yours writes into a directory something else filled first (a `dist` with a
committed `.gitkeep`, a folder another tool populates) and calls `clean()` later, adopt the
directory once, as in 2.0.0: `touch dist/.molt-output`.

The same goes for two generators of which one writes inside the other's directory (`dist` and
`dist/docs`). If the inner one writes first, `dist` already holds `docs/` when the outer one
arrives and is not marked. Let the outer one write first, or start with its `clean(true)`.

---

# Migrating from 1.x to 2.0.0

2.0.0 changes three behaviours on purpose, because each was unsafe or surprising. **No public
item was removed or changed**: the only public lines gone from `src/` since 1.1.1 are the two
`#[derive(Debug)]`, replaced by hand-written impls, and the new public fields
(`Document::html_attributes`, `SitemapUrl::alternates`) are on `#[non_exhaustive]` structs,
which could not be built with a struct literal outside the crate anyway. What changes is the
output and the runtime behaviour of code that already builds, so render your pages before and
after (the `molt-migrate` skill in `.claude/skills` has the procedure).

1. Bump the dependency: `molt-framework = "2.0"`.
2. `cargo build`; nothing should need an edit.
3. Render and diff your pages. The two rows of the table below that change markup are the
   only place output moves.
4. Run your site build once. If it calls `StaticSiteGenerator::clean` on a `dist` that Molt did
   not write, read the last section.

## Output changes (no edit needed unless you relied on the old behaviour)

| input | 1.x | 2.0.0 |
| --- | --- | --- |
| `p().child(strong()).text("after")` | `<p>after<strong></strong></p>` (text always first) | `<p><strong></strong>after</p>` |
| `p().text("a").text("b")` | `<p>b</p>` (the second call replaced the first) | `<p>ab</p>` |
| `{:?}` or a failing `assert_eq!` on a tree deeper than 128 levels | recursed once per level and aborted the process on a very deep tree | writes the first 128 levels and `...` |

`text` and `raw_text` now append where they are called. Text added before any child is still
stored as the element's content, so a leaf like `p().text("x")` costs what it did. If you
called `text` twice to overwrite, build the string once instead. The text of `Debug` is for
people to read and was never a format; for a tree up to 128 levels deep it is the text the
derive wrote.

## `StaticSiteGenerator::clean` needs the marker

`clean()` used to empty whatever `output_directory` named, and a relative path such as
`"dist"` is resolved against the current directory of the **process**. A build started from
another project (`cargo run --manifest-path ...`) emptied that project's `dist`. Now it empties
a directory only if it is missing, empty, or contains `.molt-output`. Writing a page or an asset
leaves the marker, so a site Molt builds with 2.0.0 keeps working. (Since 2.0.2 only the first
write into a missing or empty directory leaves it; see the top of this page.)

| situation | 1.x | 2.0.0 |
| --- | --- | --- |
| `clean(true)` on a `dist` Molt wrote with 2.0.0 or later | emptied | emptied (the marker is kept) |
| `clean(true)` on a `dist` made by 1.x, or by another tool, with files in it | emptied | `SsgError::UnsafeCleanTarget`, nothing removed |
| `clean(true)` on a missing or empty directory | created / left | the same, and the marker is written |
| `clean(true)` when the output directory is a symbolic link | followed | `SsgError::UnsafeCleanTarget` |

To adopt an existing directory, delete it by hand once (the next build recreates it) or create
the file: `touch dist/.molt-output`. `ssg::OUTPUT_MARKER` holds the name. The file is uploaded
with the rest of the site; it holds one line of text.

## New in 2.0.0, nothing to migrate

`Document::html_attr`, the `SeoBuilder` setters (`canonical`, `alternate`, `locale`, `robots`,
…), `SitemapUrl::alternate`, `StaticSiteGenerator::copy_dir` and `copy_asset_hashed`,
`preload_font`, `Element::csp_hash`, and `Element::find`, `find_all` and `attribute`. If you
worked around one of their absences, the workaround keeps working.
[`docs/capabilities.md`](docs/capabilities.md) has the full table, with the version each one
starts in.

---

# Migrating from 0.1.0 to 1.0.0

1.0.0 is the release where the public API stops moving. Getting there broke some of it, on
purpose, while it was still cheap. This page lists every change that needs an edit in code
that uses Molt, then the changes in *output* that need no edit but that you may notice.

Every "after" snippet below is compiled by `cargo test --doc`, so it is not a guess. The
"before" snippets are `ignore`d because they no longer compile.

## How to use this page

1. Bump the dependency: `molt-framework = "1.0"`.
2. Run `cargo build`. Each compile error maps to one section under **Compile errors**.
3. Render your pages before and after (the `molt-migrate` skill in `.claude/skills` has the
   procedure) and read **Output changes** for anything that differs.

## Compile errors

### `match` on `Node` needs a wildcard arm, and `Node::Text` holds a `Markup`

`Node` is `#[non_exhaustive]` so a new variant is not a breaking change later. `Text`, `Raw`
and `Comment` hold a `Markup`: a string with no public constructor, so
`Node::Text("<script>".into())` can no longer bypass escaping. Build nodes with `Node::text`
(escapes), `Node::comment` (neutralises) and `Node::raw` (the greppable hatch).

```rust,ignore
// before
match node {
    Node::Element(e) => e.tag().to_string(),
    Node::Text(s) => s,                       // s: String
    Node::Raw(s) | Node::Comment(s) => s,
    Node::Fragment(_) => String::new(),
}
let unsafe_node = Node::Text(user_input);     // skipped escaping
```

```rust
use molt::prelude::*;

let node = Node::from(p().text("x"));
let label = match &node {
    Node::Element(element) => element.tag().to_string(),
    Node::Text(text) => text.as_str().to_string(), // a `Markup`; derefs to `str`
    _ => String::new(),                            // `Node` is `#[non_exhaustive]`
};
assert_eq!(label, "p");

let safe = Node::text("<script>alert(1)</script>");
assert_eq!(safe.render(), "&lt;script&gt;alert(1)&lt;/script&gt;");
```

### Struct literals of `RenderOptions`, `Document`, `SitemapUrl`, `RssItem`, `RssGenerator`

These are `#[non_exhaustive]`, so a field can be added without breaking you. Use the
constructors and builders, which already existed. `RenderOptions::indent` is now private:
read it with `indent()`, set it with `with_indent`.

```rust,ignore
// before
let options = RenderOptions { pretty: true, indent: "\t".into(), xhtml_self_closing: false };
let width = options.indent.len();
```

```rust
use molt::prelude::*;

let options = RenderOptions::pretty().with_indent("\t");
assert_eq!(options.indent().len(), 1);

// `with_indent` keeps only spaces and tabs (at most 16): the indent is written at the start
// of every line, so anything else would repeat on every line of the page.
assert_eq!(RenderOptions::pretty().with_indent("<b>").indent(), "");
```

### `Layout::render` and `render_many` are `wrap` and `wrap_many`

`Layout::render` and `Render::render` had the same name, so a type that implemented both
could not call either.

```rust,ignore
// before
impl Layout for Shell {
    fn render(&self, content: Node) -> Node { /* … */ }
}
let page = Shell.render(content);
```

```rust
use molt::prelude::*;
use molt::Layout;

struct Shell;
impl Layout for Shell {
    fn wrap(&self, content: Node) -> Node {
        body().child(main_tag().child(content)).into()
    }
}

let page = Shell.wrap(p().text("hi").into());
assert_eq!(page.render(), "<body><main><p>hi</p></main></body>");
```

### `escape_text`, `escape_attribute`, `escape_xml` return `Cow<str>`

Text with nothing to escape comes back borrowed, with no allocation.

```rust,ignore
// before
let s: String = escape_text(input);
```

```rust
use molt::core::escape::escape_text;

let s: String = escape_text("a < b").into_owned(); // or `.to_string()`
assert_eq!(s, "a &lt; b");
assert_eq!(&*escape_text("plain"), "plain"); // borrowed, nothing copied
```

### `VOID_TAGS` and `WHITESPACE_SENSITIVE_TAGS` are slices

The length used to be part of the type, so adding a tag would have been a breaking change.

```rust,ignore
// before
let tags: [&str; 13] = molt::core::tags::VOID_TAGS;
```

```rust
use molt::core::tags::VOID_TAGS;

let tags: &[&str] = VOID_TAGS;
assert!(tags.contains(&"br"));
```

### `SitemapUrl::changefreq` takes a `ChangeFreq`

```rust,ignore
// before
SitemapUrl::new("https://example.com/").changefreq("weekly").priority(1.5)
```

```rust
use molt::sitemap::{ChangeFreq, SitemapGenerator, SitemapUrl};

let url = SitemapUrl::new("https://example.com/")
    .changefreq(ChangeFreq::Weekly) // or "weekly".parse::<ChangeFreq>()?
    .priority(1.5); // clamped to 1.0; NaN and infinity clear it
let xml = SitemapGenerator::generate(&[url]);
assert!(xml.contains("<changefreq>weekly</changefreq>"));
assert!(xml.contains("<priority>1.0</priority>"));
```

### `StaticSiteGenerator` returns `SsgError`

`SsgError` implements `std::error::Error` and converts into `io::Error`, so a function that
returns `io::Result` keeps working with `?`. Match on it when you want to tell a refused path
from a full disk, or to read every page that failed in a bulk build.

```rust,no_run
use molt::prelude::*;
use molt::ssg::{SsgError, StaticSiteGenerator};
use molt::Document;

fn build() -> Result<(), SsgError> {
    let site = StaticSiteGenerator::new("dist");
    site.clean(true)?;
    site.generate(&Document::new(Some("en")), "index.html", &RenderOptions::pretty())
}

fn still_works_with_io_result() -> std::io::Result<()> {
    Ok(build()?) // `SsgError` -> `io::Error`
}
# let _ = still_works_with_io_result;
```

### `parallel` implies `ssg`

`features = ["parallel"]` now brings `ssg` with it. If you turned on `parallel` without
`ssg` it did nothing before.

### JavaScript (WASM): handles are consumed

`child`, `addHead`, `addBody` and `addSeo` take their argument by value. The handle you pass
is gone afterwards; so is a handle you chained from. Using either throws
`null pointer passed to rust`. Chain calls, or keep the handle each call returns.

```js
// before: worked, but cloned the whole subtree on every call
const card = element("div");
const title = element("h1").text("Hi");
card.child(title);
title.addClass("big");   // changed `title`, but not the copy inside `card`
card.render();

// after
const card2 = element("div").child(element("h1").text("Hi").addClass("big"));
card2.render();
```

## Output changes (no edit needed)

The renderer is the same and the four golden fixtures are unchanged. These differ for the
inputs named; each one is a bug in 0.1.0 that 1.0.0 fixes.

| input | 0.1.0 | 1.0.0 |
| --- | --- | --- |
| `Node::comment("x--->")` | `<!-- x- --> -->` (closes at the first `-->`) | `<!-- x- - -> -->` |
| `Element::new("img src=x onerror=…")` | written verbatim | not rendered (tag must be a letter, then letters, digits, `-_.:`) |
| `alt="</noscript>…"` under `<noscript>`, `<iframe>`, `<xmp>`, `<script>`, `<style>`… | `<` `>` left alone | `&lt;` `&gt;` (only there) |
| `meta_name("a\"…", …)` | value unescaped | escaped |
| `ping`, `manifest`, `longdesc` = `javascript:…` | written | `#` |
| `srcset` with a `javascript:` candidate | written | `#` |
| `iframe srcdoc="<script>…"` | written | `srcdoc=""` (use `trusted_url` to opt in) |
| `<iframe src="data:image/svg+xml,…">` (also `frame`, `embed`, `object`) | written | `#` (a raster `data:` image still passes) |
| `RenderOptions::with_indent("<b>")` | `<b>` on every line | no indent |
| a control character in a feed title or sitemap | written (ill-formed XML) | dropped |
| a sitemap `<loc>` or feed `<link>` that is not `http(s)` | written | omitted |
| `RssItem` with guid `urn:uuid:…` | `isPermaLink="true"` | `isPermaLink="false"` |
| `StaticSiteGenerator::clean(".")`, a path through a symlink, `"a/"` | accepted | `SsgError` |
| `Document::render`, `audit`, `clone` on a 100,000-level tree | recursed per level, so the process could abort | renders |

## New, and worth knowing about

- `seo::json_ld(json)` and `seo::script_json(mime, json)`: JSON that is safe inside a
  `<script>`. If you wrote `script().raw_text(json)` for JSON-LD, switch.
- `RenderOptions::with_max_depth(512)`: bound the output when nesting depth is not yours.
- `Display` for `Node`, `Element` and `Document` (`{:#}` pretty-prints), `Hash`,
  `Default for Document`, `Extend for Element`, `FromIterator for Node`.
- `Element::from_static("my-card")` for a custom element whose tag is a literal.
- `sitemap::MAX_URLS`, `MAX_BYTES` and `SitemapGenerator::chunks` for sites over the
  protocol's limits.

```rust
use molt::prelude::*;
use molt::seo::json_ld;

let ld = json_ld(r#"{"@type":"Article","headline":"</script><script>alert(1)</script>"}"#);
assert!(!ld.render().contains("</script><script>"));

let tree = div().child(div().child(div().child(p().text("deep"))));
let bounded = RenderOptions::compact().with_max_depth(2);
assert_eq!(tree.render_with(&bounded), "<div><div></div></div>");
```

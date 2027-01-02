# Pitfalls

Mistakes grouped by **symptom**, so you can find yours by what you saw. Each entry says what
is going on and the fix. Behaviours pinned by the crate's golden fixtures are marked
*(fixtures)*: they are deliberate, and changing one would be a breaking change, so do not
expect them to go away.

Written for people and AI agents who *use* `molt-framework`. Which APIs exist in which version
is in [`capabilities.md`](capabilities.md).

## The output has the wrong characters

| you see | cause | fix |
| --- | --- | --- |
| `&amp;amp;` or `&amp;lt;` | you escaped before calling `text()`/`attr()`, which escape themselves | pass the raw value |
| `<b>` shown literally on the page | you used `text()` for markup | `raw_text()` / `Node::raw()` **only for markup you wrote** |
| an apostrophe becomes `&#x27;` in HTML but `&apos;` in the sitemap | three escapers exist on purpose *(fixtures)* | do not unify them; |
| `<` is not escaped inside `alt="…"` | attribute escaping leaves `<` `>` alone *(fixtures)* | it is escaped automatically under `noscript`/`iframe`/`script`/`textarea`/`title`/… |
| markup breaks out of a `<noscript>`, `<iframe>`, `<textarea>` or `<script>` whose child you rendered yourself | `Node::raw(child.render())`: rendered on its own, the child does not know that its parent reads text, so the `<` `>` in its attribute values are not escaped and a comment in it is written | add the element itself, `.child(child)`; `Node::raw` only for markup you wrote |
| an attribute value breaks out of its quotes | you used `Attribute::raw`, which does **not** escape (it still runs the URL policy) | `Attribute::new`; `raw` only for a value you wrote and already escaped, with a comment |
| `href="#"` where you wrote a URL | the URL policy blocked `javascript:`, `vbscript:`, `data:text/html` | use a real URL; `trusted_url` only for a URL **you** wrote |
| `<use href="#">` where you wrote a `data:` URL, or `to="#"` on a `<set>` or an `<animate>` | since 2.1.0 no `data:` URL is written on an SVG `<use>`, nor one that is not a raster image in an animation that could write it there: the element it names is copied into the page, handlers included | refer to a fragment (`#icon`) or a sprite file (`/sprite.svg#icon`); `trusted_url` only for a `data:` URL **you** built |
| `<b>` in a feed item shows as bold in the reader, or text with `<` in it loses a piece there | a feed reader reads an RSS `<description>` as HTML; Molt escapes it for XML only | for text, pass `escape_text(text)` as the description; pass markup only when you wrote it |
| the browser refuses an inline script whose hash came from `csp_hash` | before 2.1.0 the hash was of the bytes, and a source file with Windows line endings has a CR the browser's parser drops | upgrade to 2.1.0, or normalise the line endings of the source |

## Something I added is missing

| you see | cause | fix |
| --- | --- | --- |
| children of `<img>`, `<br>`, `<input>` vanish | void elements take no children or content *(fixtures)* | wrap in a container |
| an element and all its children render nothing | its tag name is invalid (space, `<`, `>`, leading digit, …) | use a valid name: letter, then letters/digits/`-_.:` |
| an attribute is missing | its name holds a space, quote, `=`, `<`, `>`, `/`, a control character, or is empty | fix the name |
| a boolean attribute shows as `required="true"` | you used `attr("required", "true")` | `bool_attr("required")` |
| nothing renders for a false `@if` | by design: an empty fragment writes no blank line | — |
| a comment inside `<script>`, `<style>`, `<noscript>`, `<iframe>`, `<textarea>` or `<title>` is missing | the browser reads those elements as text: `<!-- … -->` there is not a comment, and a closing tag in it ends the element, so since 2.0.2 it is not written | in a script or a style, write the language's own comment with `raw_text`; otherwise put the comment outside the element |
| `clean()` answers `UnsafeCleanTarget` for a directory the build just wrote into | the directory had something in it before Molt wrote there (a file, a `.DS_Store`, a sub-directory another generator made), so since 2.0.2 the writes did not mark it as Molt's | start the build with `clean(true)` on a missing or empty directory, or adopt it once: `touch dist/.molt-output` |
| the head has no `og:image`, `og:url` or `twitter:image`, or no `og:image:width` and `og:image:alt` | since 2.1.0 a tag with nothing to put in it is not written (2.0.2 wrote `content=""`), and the tags that describe the image go with it | call `.image(…)` and `.url(…)` on the `SeoBuilder` |
| the feed's `<atom:link rel="self">` points at the wrong URL | it is taken to be `feed.xml` under the channel link | since 2.1.0, `RssGenerator::self_link(url)` |
| `copy_asset` or `write_file` fails with `AlreadyExists` and the path of a `.molt-<pid>-<n>.tmp` file | something is already at the name of the temporary file: usually one a killed build left, met again because the new build has the same process id (a container) | delete the file the error names, or start the build with `clean(true)` |

## The output has the wrong shape

| you see | cause | fix |
| --- | --- | --- |
| `Element::render()` is one line, `Document::render()` is indented | asymmetric on purpose *(fixtures)* | `render_pretty()` / `render_compact()` / `RenderOptions` |
| `<pre>`/`<code>`/`<textarea>` contents are not indented | their whitespace is displayed *(fixtures)* | — |
| `iframe().self_closing(true)` renders `<iframe></iframe>` | HTML has no self-closing form for `iframe`, `script`, `textarea` and the other raw-text tags; left open, the element takes the rest of the page as its text (since 2.0.2) | — |
| `set_id`/`set_style`/`set_role` replaced my value | those three replace; every other setter appends *(fixtures)* | call it once, or use `attr` |
| `text("a").text("b")` renders `ab`, and `.child(x).text(y)` puts `y` after `x` | `text` and `raw_text` append in call order since 2.0 (#110); before 2.0 they replaced and always came first | build the string first if you meant to replace |
| `add_class("a").add_class("b")` gives `class="a b"` | classes append, space-joined | — |
| `<html lang="My site">` | `Document::new` takes the *language*, not the title | `Document::new(Some("en"))`, and `head_children([title().text("My site")])` |
| attributes are in insertion order | not sorted, on purpose | do not ask for sorting in the crate |
| pretty output of a deep tree is enormous | one indent per level per line: O(depth²) | render compact, or `with_indent("")`, or bound depth |

## It will not compile

| you see | cause | fix |
| --- | --- | --- |
| "cannot construct `Node::Text` / struct literal of a `#[non_exhaustive]` type" | `Markup` and the 1.0 structs have no public constructors | `Node::text()`, `Document::new`, `RenderOptions::pretty()`, `SitemapUrl::new(..)` |
| `match node { … }` is non-exhaustive | `Node` is `#[non_exhaustive]` | add a `_ =>` arm |
| `Layout::render` not found | renamed to `wrap`/`wrap_many` (it clashed with `Render::render`) | rename |
| `changefreq("weekly")` mismatched types | it takes `ChangeFreq` now | `ChangeFreq::Weekly`, or `"weekly".parse()` |
| `escape_text(x)` is not a `String` | returns `Cow<str>` | `.into_owned()` or `.to_string()` |
| `E0618` "expected function, found …" on `title()`, `link()`, `label()`, `span()` | a local variable or parameter with the same name shadows the constructor (reported while building the official site) | rename it (`page_title`) |
| the error of `StaticSiteGenerator` is not `io::Error` | it is `SsgError` | `?` converts it into `io::Error`; or match its variants |

## JavaScript / WASM

| you see | cause | fix |
| --- | --- | --- |
| `null pointer passed to rust` | you used a handle after passing it to `child`/`addBody`/`addHead`/`addSeo`, or after chaining from it | chain calls, or keep the handle each call returns |
| `renderPretty` missing on a document | documents have `render()` (pretty), `renderCompact()`, `renderWithIndent()`, `renderWithOptions()` | use those |

## Tests

| you see | cause | fix |
| --- | --- | --- |
| a deep-tree test aborts with a stack overflow in `assert_eq!` | before 2.0 the failure message formatted the tree with a recursive `Debug` | on 1.x compare with `assert!(a == b)`; since 2.0 `Debug` stops at 128 levels (#79) |
| a test needs "the `<a>` inside this tree" | there was no way to search a tree | since 2.0, `Element::find`, `find_all` and `attribute`; see [`capabilities.md`](capabilities.md) |
| `debug_assert_accessible` stops a debug build that passed on 2.0.2 | since 2.1.0 `audit` reports a link or a button whose content says nothing (an image with `alt=""`, an icon with no label), where any child used to count | give it text, an `aria-label` or a `title`; the list is in `MIGRATION.md` |
| `audit_document` says nothing about a `for` or an `aria-labelledby` that names no id | the page holds raw markup (`Node::raw`, `raw_text`), which may hold the id, so the rules that say something is missing stand down | build that part of the page from elements, or check it in the browser |
| `audit_document` reports `hidden-focus` on a link, a button or a field | it carries `aria-hidden="true"` and the keyboard still stops on it, so a screen reader says nothing there | add `tabindex="-1"` to it, put `inert` or `hidden` on the part of the page that is closed, or drop the `aria-hidden`. If a style sheet takes it out of the page (`display: none`), which the audit cannot see, filter the rule out |
| `audit_document` reports a page you audited clean with `audit` | it runs the rules only a page can decide: language, title, a label that really points at the field, ids | fix them, or filter on `A11yIssue::rule` |

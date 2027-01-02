# Changelog

All notable changes to this project are documented here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

`molt-framework` 0.1.0 was its first release; 1.0.0 froze the public API; 2.0.0 is the first release since that changes behaviour (see [`MIGRATION.md`](MIGRATION.md)). The `winged-rust 1.0.0` and
`winged-rust 1.0.1` entries at the bottom are the crate's earlier history under its old name
and are a different version line.

## [Unreleased]

## [2.1.0] - 2027-01-02

Adds a page-wide accessibility audit and two helpers, and fixes what a review of 2.0.2 found,
four of the fixes under *Security*: upgrade. No public item was removed or changed. The
rendered output changes only for the inputs listed in [`MIGRATION.md`](MIGRATION.md), and the
four golden fixtures are unchanged.

### Security

Found in an audit of the output surface of 2.0.2 and in the review of its fixes. Nothing gets
past the escapers: each entry is a URL or a path the policy should have refused and did not.
Each fix changes what is written for the input it names and nothing else: the four golden
fixtures are unchanged. The rows a site can find in its own output are in
[`MIGRATION.md`](MIGRATION.md).

- `StaticSiteGenerator` no longer marks a directory that already had files when the output
  directory is spelled through a component that does not exist yet. With
  `StaticSiteGenerator::new("site/../public")`, `site` absent and `public` holding someone's
  files, the system reports the path as not found; the first write took that for a missing
  directory, created `site`, and left `.molt-output` in `public`, which `clean()` then
  accepts under its plain name. The question is now asked again once the path exists. A
  build that spells its output directory this way should look for a `.molt-output` in a
  directory Molt did not create, and delete it.
- A `data:` URL in the `href` or `xlink:href` of an SVG `<use>` is written as `#`, whatever
  its media type. `<use>` copies the element the URL names into the page's own tree, handlers
  and links included, so `Element::new("use").attr("href", untrusted)` let `untrusted` bring
  markup into the page in an engine that loads `data:` there. A fragment (`#icon`) and a
  sprite file (`/sprite.svg#icon`) are untouched.
- The same URL no longer reaches that `href` through an SVG animation. In `values`, `to`,
  `from` and `by` of `<set>` and the `<animate…>` elements, a `data:` URL that is not exactly
  a raster image is written as `#`: `<set attributeName="href" to="data:…">` writes its value
  into the `href` of the `<use>` it animates. A script URL there was already refused. A
  `data:image/png` (or `jpeg`, `gif`, `webp`, `avif`, `bmp`), which an animated `<image>`
  changes to, is written as before.
- `imagesrcset`, the `srcset` of a `<link rel="preload">`, is checked like `srcset`: with a
  `javascript:` or a `data:text/html` candidate in it the attribute is written as `#`. It is
  an image fetch, so nothing ran; the two attributes now agree, and so does
  `url_policy::is_blocked("imagesrcset", …)`.

### Added

- `image_sized(src, alt, width, height)` writes an `<img>` with its intrinsic size, so the
  browser reserves the box before the file arrives and the page does not shift when it
  loads. `image` is unchanged.
- `script_deferred(src)` writes `<script src="…" defer>`: the file is fetched while the page
  is read and run once it has been parsed, so the script does not hold the page up.
  `script_src` is unchanged, and its docs now say that it stops the parser.
- `RssGenerator::self_link(url)` says where the feed is published, for its
  `<atom:link rel="self">`. Without it the generator still assumes `feed.xml` under the
  channel link, which is wrong for a feed saved anywhere else. A value that is not an absolute
  `http(s)` URL is not written.
- `accessibility::audit_document(&Document)` audits a whole page, and borrows it where
  `audit(&page.root().into())` copied it. It runs the rules of `audit` and the ones only a page
  can decide: the page says its language (`Document::new(Some(..))` or a `lang` on `<html>`);
  the `<head>` has a `<title>` with text; an `<input>`, a `<select>` or a `<textarea>` has a
  label that is really there (an `id` counts only when a `<label for>` on the page points at
  it); a `for`, an `aria-labelledby` or an `aria-describedby` names an id the page has, and
  that id is on one element; a heading has text; an `<area href>` has an `alt`; the viewport
  does not stop zoom (`user-scalable=no`, or a `maximum-scale` below 2); a link, a button, a
  field or anything with a `tabindex` of 0 or more does not carry `aria-hidden="true"`, where
  the keyboard would stop and a screen reader say nothing (one that cannot be reached is left
  alone: `tabindex="-1"`, `disabled` on it or on a `<fieldset>` around it, `hidden` or `inert`
  on it or around it). What is *under* a hidden element is not looked at for this, whatever it
  says of itself: a closed dialog or menu is usually taken out of the page by the style sheet,
  which a tree does not show. On a page that holds
  raw markup (`Node::raw`, `raw_text`) the rules that say something is missing from the page
  stand down, because the raw markup may be where it is.
- `A11yIssue::rule`, an `A11yRule`: which check found the issue, with a stable name
  (`as_str()`: `"image-alt"`, `"link-name"`, …) and the WCAG success criterion it serves
  (`wcag()`: `"1.1.1"`). The name is what the rule prints as and what `str::parse` reads back
  (`"link-name".parse::<A11yRule>()`, with `ParseA11yRuleError` for any other text), so a list
  of rules to skip can come from a file. `A11yIssue` implements `Display`, one line for a
  build log: `<img>: an image needs an alt attribute; … (image-alt, WCAG 1.1.1)`.
- `Role` implements `AsRef<str>` and `Display`, so `nav().set_role(Role::Navigation)` compiles
  without `.as_str()`.

### Changed

- Rendering is faster where there are many elements: `core::tags::is_void`, asked once for
  every element written, scans the 13 void tags instead of binary-searching them. Measured
  with criterion on the 2.0.2 tree, old and new run alternately, three rounds:
  `phases/render/10000` 329–351 → 226–234 µs, `wide/compact/1000` 34.5–41.8 → 25.3–29.8 µs,
  `wide/pretty/1000` 36.8–42.7 → 28.7–31.7 µs, `document/50-cards/compact` 5.59–5.93 →
  4.00–4.31 µs. The output is the same bytes, and `VOID_TAGS` is still in alphabetical
  order.

### Fixed

- `Element::csp_hash` hashes a CR LF, and a CR on its own, as one LF. An HTML parser
  normalises line endings before it reads anything, and the browser hashes what it parsed, so
  a script or a style sheet kept in a file with Windows line endings got a hash the browser
  refused. The page is still written as it was given.
- The feed's `<atom:link rel="self">` has one slash before `feed.xml` when the channel link
  ends in `/`: `RssGenerator::new(_, "https://example.com/", _)` wrote
  `https://example.com//feed.xml`. A channel link with no host (`https:///`) gets no self
  link.
- `seo::open_graph`, `seo::open_graph_article`, `seo::twitter_card` and `SeoBuilder::build` no
  longer write `og:image`, `og:url` or `twitter:image` with an empty `content`. A builder on
  which `image` or `url` was never called wrote `<meta property="og:image" content="">`, which
  does not say "no image": it gives the empty string as its address. The tag is now left out,
  as `keywords` already was, so the list those functions return is shorter by one for each.
  The tags that describe the image go with it: `SeoBuilder::image_size` and `image_alt`
  write `og:image:width`, `og:image:height`, `og:image:alt` and `twitter:image:alt` only when
  `image` was called.
- A sitemap priority of negative zero (`priority(-0.0)`, or the result of a calculation such
  as `-0.0 * weight`) is written as `0.0`. It was inside the range as a number and was
  written with its sign, `<priority>-0.0</priority>`.
- `accessibility::audit` reported fields that need no label and missed names that are not
  there. `debug_assert_accessible` follows it, so a debug build can now stop on a defect it
  used to let through. No longer reported:
  - `<input type="hidden">` (`hidden_input("_csrf", …)` was), `type="submit"` and
    `type="reset"`, which the reader never meets or the browser names;
  - an `<input>` inside a `<label>`;
  - an `<input>`, a `<button>` or a link whose only name is a `title`;
  - an `<a>` without `href`, which is not a link;
  - a button with `aria-hidden="true"`, which is not announced;
  - anything that is not written: what was given to a void or a self-closing element, and
    everything under an unsafe tag name.

  Now reported:
  - a link or a button whose content says nothing: only an image with `alt=""` or with no
    `alt`, only empty elements, an icon with no label, text under `aria-hidden="true"`, the
    text of a `<style>`, a `<script>` or a `<template>`. Any child used to count as a name.
    A custom element (`<app-icon>`), a `<slot>` and a `Node::Raw` still count, since what
    they show cannot be read from the tree, and so does an element with a `title`;
  - an `aria-label`, an `aria-labelledby` or a `title` that is empty or blank, and an `id`
    that is empty, which is no id;
  - `<input type="image">` without an `alt` (an `id` was enough) and `<input type="button">`
    with an `id` and no `value`;
  - a tag or an attribute name that is not in lower case: `Element::new("IMG")` without an
    `alt` was not looked at.

  A link under `aria-hidden="true"` with an element inside it is still accepted. Issues still
  come in document order, and the five rules of `audit` are the same five: the new ones are in
  `audit_document`, and cannot stop a build that does not call it. The wording of some
  messages changed (an unlabelled input now reads "a field needs a label around it, one that
  points at its id, or an aria-label"), and the `Debug` text that `debug_assert_accessible`
  prints has the new `rule` field: tell findings apart by `A11yIssue::rule`, not by the
  sentence.

### Documentation

- `RssItem` says which language its description is read in: a feed reader reads an RSS
  `<description>` as HTML, so text that came from a visitor goes through `escape_text` first.
  The output is unchanged; whether the field should be text by default is an open decision in
  `SECURITY.md`.
- The grep that finds the escape hatches names all their spellings: `raw(…)` inside `html!`
  and `rawText`, `rawChild` and `trustedUrl` from JavaScript were missed by the one in the
  README. `script()` and `style()` no longer say their content "is not escaped by default":
  `text()` escapes there too, which breaks code and protects nothing.
- `SECURITY.md` gives the whole reason a `data:` document in an `href` is left alone (in a
  frame it does load, in an origin of its own), and its *Supported versions* no longer speaks
  of 2.0.0 as still to come.
- `Element::csp_hash` no longer says its result is also the value of an `integrity`
  attribute: that one is the hash of a file's bytes as they are served. `seo::common` says
  what it writes and in which order.
- The docs of `molt::wasm`, `molt::core::escape` and `SeoBuilder` pointed at a file under
  `docs/history/`, which is not in the published crate, so on docs.rs the pointer led nowhere.
  Each now says what it meant in its own words, and `scripts/check-knowledge-base.sh` fails
  when code, a test or a script names that directory.
- `docs/performance.md` and its Portuguese version gain two items, a script that does not hold
  the page up and an image with its size, each marked as how the platform behaves and not as
  something the official site measured.
- `scripts/verify.sh` rebuilds the crate when the build cache holds the copy that
  `cargo package` or `cargo publish --dry-run` built: cargo takes that copy for the library,
  and the tests then run code that is not the checkout's. Not in the published crate.

## [2.0.2] - 2026-12-29

A security release: upgrade. No public item changed. The rendered output changes only for the
unsafe inputs listed below, and `StaticSiteGenerator` refuses some writes it used to make; the
steps are in [`MIGRATION.md`](MIGRATION.md).

### Security

Found in a review of the output surface. Each fix changes what is written for the input it
names and nothing else: the four golden fixtures are unchanged. The rows a site can find in
its own output are in [`MIGRATION.md`](MIGRATION.md).

- A comment under an element the browser reads as text is no longer written. In `<script>`,
  `<style>`, `<noscript>`, `<iframe>`, `<textarea>`, `<title>`, `<xmp>`, `<noembed>` and
  `<noframes>` there are no comments, so `<!-- … -->` was the element's text and a
  `</noscript>` in it ended the element: `noscript().child(Node::comment(untrusted))` let
  `untrusted` write markup.
- `<textarea>` and `<title>` join the raw-text set. Under them `<` and `>` in a descendant's
  attribute value are written as `&lt;` and `&gt;`, as under `<noscript>`; before, a
  `</textarea>` in such a value ended the element.
- The raw-text set is matched without regard to ASCII case, as a browser matches tag names.
  `Element::new("NOSCRIPT")`, `"Script"` and `"TextArea"` were ordinary elements to the
  writer and raw text to the browser, so nothing above applied under them. The tag is still
  written as given. `core::tags::is_void` and `is_whitespace_sensitive` are unchanged: they
  match lower case only, and a mismatch there changes the shape of the markup, not who
  controls it.
- A raw-text element marked `self_closing(true)` is written with its closing tag:
  `<iframe src="/x"></iframe>`. HTML has no self-closing form for it, so `<iframe>` and
  `<iframe />` left the element open, the rest of the page became its text, and a
  `</iframe>` in a later attribute value ended it.
- `StaticSiteGenerator::copy_asset`, `copy_dir` and `copy_dir_where` refuse to copy when
  something already sits at the temporary name. `fs::copy` followed a symbolic link left
  there (the name is the file name, the process id and a counter), overwrote the file it
  pointed at, and left the link as the asset. `write_file` and `generate` already refused.
  A temporary file left by a killed build is refused the same way.
- A write into an output directory that already had something in it no longer leaves the
  `.molt-output` marker there. Any write did, after which `clean()` emptied a directory Molt
  had not made. The first write into a missing or empty directory still marks it, and so
  does `clean(true)`. **A marker that 2.0.0 or 2.0.1 left in such a directory is still there
  and still believed: delete it** (`MIGRATION.md`, step 4).
- No output path can name `.molt-output`. `write_file`, `generate`, `copy_asset` and
  `copy_asset_hashed` answer `SsgError::InvalidPath` for a path with a component that is the
  marker's name, in any case and in the spellings a filesystem folds into it (trailing dots
  and spaces, a `:stream` suffix, the invisible characters HFS+ ignores). Before,
  `write_file("x", ".molt-output")`, or a page whose slug was `.molt-output`, made the marker
  in a directory Molt had not made, and `clean()` then emptied it.
- `copy_dir` and `copy_dir_where` leave a `.molt-output` found in the source behind. Copying
  a directory Molt had built into one that had files marked the second as Molt's.
- `clean()` takes only a regular file for the marker. A directory or a symbolic link named
  `.molt-output` is not it.
- `copy_dir` no longer copies the output directory into itself when that directory lies
  inside the source and did not exist before the call, nor the directory the copy lands in:
  `copy_dir(&out, "backup")` nested `backup/backup/…` until the path was too long.
- URL policy. `&sol;` is decoded as `&colon;` is, so a raw `data:text&sol;html,…` is written
  as `#`. On `iframe`, `frame`, `embed` and `object` a `data:` URL passes only when its media
  type is exactly a raster type: `image/png+xml` passed as a prefix match. A `srcset` is
  decoded before it is split into candidates. On the SVG animation elements (`animate`, `set`
  and the other `animate…` tags) `values`, `to`, `from` and `by` are written as `#` when any
  item is a script URL, because `attributeName="href"` makes them a link's target.

### Changed

- What the fixes above cost, with 2.0.1 and this version run alternately. The pretty render
  of a wide, flat tree is about 3% slower (`wide/pretty/1000` 40.1–42.1 µs to 41.7–45.7 µs);
  every other render benchmark is inside the spread between runs. A site build pays for its
  filesystem checks: 1,000 pages 108–111 ms to 109–113 ms, 1,000 small assets 155–156 ms to
  157–163 ms.
- `Cargo.lock` moves five crates of the test suite's dependency graph off versions that
  `cargo deny` refuses: `serde`, `serde_core` and `serde_derive` 1.0.229 and `pin-project-lite`
  0.2.17 were yanked, and `serde_json` 1.0.151 has three advisories (RUSTSEC-2026-0649, -0650
  and -0659). They come in through `criterion` and `wasm-bindgen-test` only, so the library and
  its two optional dependencies are unchanged, but the advisory check in CI and in
  `scripts/verify.sh` failed on every branch.

### Fixed

- `Element::csp_hash` hashes the children as they are written inside the element, with `<`
  and `>` escaped in attribute values and comments left out, so the hash matches the page for
  a `<script>` or `<style>` built from child nodes. It also answers for a tag that is not in
  lower case. A hash copied into a header for a script or style that has a comment child has
  to be computed again, because the comment is no longer on the page.
- The nightly Fuzz workflow had never built its targets: every scheduled run since it reached
  `main` failed before fuzzing a single input. `cargo fuzz` builds for the platform the
  `cargo-fuzz` binary was compiled for, its only Linux release binary is musl, and the
  sanitizers do not link there. `scripts/fuzz.sh` now names the target, the host of the nightly
  toolchain (#156). Not in the published crate.

## [2.0.1] - 2026-10-26

A patch release. No public item and no rendered output changed, so there is nothing to migrate.

### Changed

- `GETTING_STARTED.md` and its Portuguese edition list the constructors whose name is not the
  tag, `main_tag()`, `html_tag()` and `label_for(id)`, with the reason for each and a doctest
  that renders them (#151). Documentation only: no public item or output changed.
- The release pipeline's pinned actions moved to `crates-io-auth-action` 1.0.6,
  `install-action` 2.87.30 and `rust-cache` 2.9.3 (#148, #149, #150), and Dependabot now opens
  its pull requests against `develop` (#152). None of this is in the published crate.

### Fixed

- A doc comment of `Debug for Element` linked to a private constant, which broke the rustdoc
  build for GitHub Pages (`-D warnings`). The published crate and docs.rs were not affected,
  but the 2.0.0 source still carried the comment; 2.0.1 is the first release without it
  (#147). `scripts/verify.sh` now builds the rustdoc the same way.

## [2.0.0] - 2026-10-22

A major release. The public API only grows: no public item was removed or changed, and the
new ones are listed under *Added*. The rendered output and the runtime behaviour change in
three places, on purpose: `text()` and `raw_text()` append in call order, `clean()` needs the
`.molt-output` marker, and `Debug` stops at 128 levels. Each is under *Breaking*, *Security* or
*Fixed* below, with its row in [`MIGRATION.md`](MIGRATION.md) (1.x to 2.0.0).

### Breaking

- `Element::text` and `Element::raw_text` append at the position of the call instead of
  replacing a content slot that always rendered before the children. `p().child(x).text(y)`
  now renders `y` after `x`, and calling `text` twice renders both (#110). A row in
  `MIGRATION.md`'s *Output changes* table.
- `StaticSiteGenerator::clean` only empties a directory that is missing, empty, or holds the
  `.molt-output` marker. Writing a page or an asset leaves the marker, so a site Molt built
  keeps working; a `dist` made before 2.0.0, or by anything else, is refused once with
  `SsgError::UnsafeCleanTarget` (#115). A row in `MIGRATION.md`.

### Security

- `clean()` with a relative path no longer empties the `./dist` of whatever directory the
  process runs from: the output directory has to carry the marker. A symbolic link as the
  output directory is refused too (#115).

### Added

- `scripts/check-changelog.sh`, step 8 of `scripts/verify.sh`: fails when a public item
  added since the last release tag is not named in `[Unreleased]`. The CI verify job now
  fetches the tags for it (#134).
- `Document::html_attr` and `Document::html_attrs`: attributes on `<html>` after `lang`
  (`data-theme`, `dir`, `class`), written the same by `render`, `render_compact`, `render_to`
  and `root()`. `Document` gains the public field `html_attributes` (#111).
- `SeoBuilder` setters `robots`, `viewport`, `canonical`, `alternate` (repeatable, `x-default`
  included), `locale`, `locale_alternate`, `image_size`, `image_alt`, `theme_color` and
  `color_scheme`. Each tag is written only when its setter is called, in a fixed order, so
  a builder that does not call them renders what it did before (#112).
- `StaticSiteGenerator::copy_dir` and `copy_dir_where`: copy a directory tree into the output
  directory, atomically per file, with a name filter. Symbolic links in the source are skipped
  and the output directory is never copied into itself. Returns the number of files (#113).
- `ssg::OUTPUT_MARKER`, the name of that file.
- `SitemapUrl::alternate(hreflang, href)` and the public field `alternates`: other-language
  versions written as `<xhtml:link rel="alternate">`. `xmlns:xhtml` is declared only when one
  is written; a pair with a non-`http(s)` URL or a malformed language tag is left out (#114).
- `Element::find`, `Element::find_all` and `Node::find`, `Node::find_all`: search a tree for
  elements by tag, in document order, with an explicit stack and without cloning; and
  `Element::attribute(name)`, the value as written into the markup. For asserting on a built
  tree in a test. There is no `text_content`: text is stored escaped, so it would have to
  return markup, and `find(..).render()` already says that (#116).
- `preload_font(href)`: `<link rel="preload" as="font" …>` that always carries `crossorigin`
  (per the web platform, without it the font is fetched twice; not exercised by the tests)
  and takes `type` from the extension (#128).
- `Element::csp_hash`: the `sha256-…` hash of what a `<script>` or `<style>` holds, for a
  Content-Security-Policy that lists inline content instead of allowing `'unsafe-inline'`.
  SHA-256 and base64 are written in the crate, so there is still no dependency (#127).
- `StaticSiteGenerator::copy_asset_hashed(from, dir)`: copies a file to `dir/name.<hash>.ext`
  (64-bit FNV-1a of the content) and returns the URL, so CSS and JS can be cached for a year
  without serving a stale copy after a rebuild. It renames one file and rewrites no `import`
  or `url(...)`; the doc says how to work with that (#126).
- `.github/workflows/fuzz.yml`: the four fuzz targets run every night and on demand, on
  nightly Rust with a pinned `cargo-fuzz`, with the corpus kept between runs and a crashing
  input uploaded as an artifact. It is outside the pull-request gate, so a red run never blocks
  a merge. `scripts/fuzz.sh` now runs every target even after one fails (#91).

### Fixed

- `Debug` for `Node` and `Element` no longer aborts the process on a deeply nested tree. It
  was a derive that recursed once per level, so `{:?}` and the failure message of
  `assert_eq!` on a 100,000-level tree overflowed the stack. It is now written by hand, prints
  what the derive printed down to 128 levels, and writes `...` below that (#79).

### Documentation

- The official Claude Code skill, `using-molt-framework`, is documented in the README (and its
  pt-BR copy), `docs/agents.md` and `llms.txt`: its repository is
  [`molt-framework-skill`](https://github.com/micheltlutz/molt-framework-skill), installed with
  `/plugin marketplace add` and `/plugin install`, or with `npx skills add`. It is submitted to
  Anthropic's plugin directory and waiting for review.
- The README, its pt-BR copy, the getting-started guides, `SECURITY.md`, `CONTRIBUTING.md`
  and `ROADMAP.md` describe 2.0: install lines say `"2.0"`, the feature lists name the new
  APIs, 1.x stops receiving fixes, and the roadmap is the 2.x line. `MIGRATION.md` has one
  section for 1.x to 2.0.0 (output changes, `clean()` and the marker, what is new).
- `docs/capabilities.md`, `docs/pitfalls.md`, `docs/agents.md` and `llms.txt`, which ship in
  the published crate (the `.claude/` notes do not): is there an API for X by version and what
  is out of scope on purpose, the symptom-to-fix tables, a block to paste into a project's
  `AGENTS.md`, and an index in the llmstxt.org format. `scripts/check-knowledge-base.sh` checks
  that they are in `cargo package --list` and that their links resolve (#135).
- The official site, https://www.molt-framework.io, is linked from `Cargo.toml` (`homepage`,
  so crates.io shows it), the READMEs, the getting-started guides and the crate documentation
  (#117).
- `docs/performance.md` (and `docs/pt-BR/performance.md`): a checklist for shipping a fast
  site built with Molt. Each item says whether it was measured by the site's author, is
  general web behaviour, or is run as a doc test here (#129).

## [1.1.1] - 2026-10-22

A documentation release. The public API and the rendered output do not change; the
README on crates.io and the guides on docs.rs do.

### Documentation

- `docs/new-to-rust.md`: a walkthrough for someone who has never used Rust (install, `cargo new`,
  `cargo add`, `cargo run`, writing a page to disk and opening it), with a table of the errors a
  newcomer hits. `GETTING_STARTED.md` and `README.md` now cover a new project and an existing
  one separately, and say how to run the snippets. The Axum example in `README.md` is now a
  complete program (it was missing the `Document` import and the `axum`/`tokio` dependencies).
- Portuguese (pt-BR) translations of `README.md`, `GETTING_STARTED.md` and
  `docs/new-to-rust.md` in `docs/pt-BR/`. The English files stay the reference; the translated
  `GETTING_STARTED.md` is a doc test too, so its snippets cannot drift from the API.

## [1.1.0] - 2026-10-21

A minor release: new form helpers. Nothing in the existing public API or in rendered output
changes.

### Added

- Form helpers, the low-level shapes for form-heavy pages: `select_named`, `select_from`,
  `select_multiple_from`, `options_from` (one `<option>` per `(value, label)` pair from any
  iterator, with the selected value marked), `option_valued`, `optgroup_labeled`,
  `textarea_named`, `checkbox_named`, `radio_named`, `hidden_input` (the shape of a CSRF
  field, with whatever name the framework expects) and `fieldset_legend`. Values and labels
  are escaped on entry like everything else.
  ([#94](https://github.com/micheltlutz/molt/issues/94))

### Security

- crates.io now requires Trusted Publishing for every new version of `molt-framework`, and the
  `CARGO_REGISTRY_TOKEN` repository secret is deleted. 1.0.1 was the first release published
  through the OIDC path (#77).

### Documentation

- The repository is organised as a Claude Code project. `AGENTS.md` is the map; the rules
  live in `.claude/rules/`, one file per topic and scoped to the files they govern, with
  `code-style.md` and `git-workflow.md` loaded in every session; the recipes are slash
  commands in `.claude/commands/` (`/verify`, `/add-element`, `/fix-bug`, `/review`,
  `/security-audit`, `/golden`, `/lesson`, `/release`); three read-only reviewers live in
  `.claude/agents/`. `scripts/check-knowledge-base.sh` also checks the links, the `paths:`
  globs and the tables in `AGENTS.md`. Nothing in the crate changes.
- A new logo: an isometric paper stack shedding its top sheet, with the feather, on the
  paper tile of the design system (`molt-logo.png`). It replaces `molt-logo.jpg` in the
  README and is now the rustdoc logo and favicon (`html_logo_url`, `html_favicon_url`).

## [1.0.1] - 2026-10-19

A patch release: nothing in the public API or in rendered output changes.

### Security

- The release workflow publishes through crates.io Trusted Publishing
  (`rust-lang/crates-io-auth-action`, OIDC, `id-token: write` on the publish job only). The
  token exists for one job and is revoked at its end; the long-lived `CARGO_REGISTRY_TOKEN`
  repository secret is no longer read and is being retired (#77).

### Documentation

- The `html!` syntax table shows the string-key form for hyphenated attribute names
  (`"data-id" = x`, `"hx-post" = …`), which the macro already accepted; a test pins its parity
  with the builder (#93).
- README gains *Serving the output*: how to return a page from Axum or any other framework
  without a feature or a dependency in the crate. `ROADMAP.md` records that framework
  integrations and async streaming are deliberately not planned (#92, #95).

## [1.0.0] - 2026-10-17

The 1.0.0 hardening release. Everything under **Breaking** needs a change in code that
calls the API; [`MIGRATION.md`](MIGRATION.md) shows each one, before and after. Issue
numbers are in [micheltlutz/molt](https://github.com/micheltlutz/molt/issues).

### Breaking

- **`Node` is `#[non_exhaustive]`**, and `Node::Text`, `Node::Raw` and `Node::Comment` hold a
  `Markup`, a string with no public constructor. `Node::Text("<script>".into())` no longer
  compiles; build nodes with `Node::text` (escapes), `Node::comment` (neutralises) and
  `Node::raw` (the greppable hatch). A `match` on `Node` needs a `_` arm.
  ([#13](https://github.com/micheltlutz/molt/issues/13),
  [#14](https://github.com/micheltlutz/molt/issues/14))
- **`#[non_exhaustive]`** on `Role`, `A11yIssue`, `RenderOptions`, `Document`, `SitemapUrl`,
  `RssItem` and `RssGenerator`: build them with their constructors, not struct literals.
- **`RenderOptions::indent` is private.** Read it with `indent()`; `with_indent` keeps only
  spaces and tabs, at most 16. ([#28](https://github.com/micheltlutz/molt/issues/28))
- **`Layout::render` and `Layout::render_many` are `wrap` and `wrap_many`**, because they
  collided with `Render::render`. ([#18](https://github.com/micheltlutz/molt/issues/18))
- **`escape_text`, `escape_text_with_slashes`, `escape_attribute` and `escape_xml` return
  `Cow<str>`**, borrowed when nothing needed escaping.
  ([#21](https://github.com/micheltlutz/molt/issues/21))
- **`VOID_TAGS` and `WHITESPACE_SENSITIVE_TAGS` are `&[&str]`**, not arrays with a length.
  ([#16](https://github.com/micheltlutz/molt/issues/16))
- **`SitemapUrl::changefreq` takes a `ChangeFreq`** instead of text; `priority` is clamped to
  `0.0..=1.0`. ([#20](https://github.com/micheltlutz/molt/issues/20))
- **`StaticSiteGenerator` returns `SsgError`**, not `io::Error`. It converts into
  `io::Error`, so `?` in a function returning `io::Result` still works.
  ([#19](https://github.com/micheltlutz/molt/issues/19))
- **WASM:** `child`, `addHead` and `addBody` take their element **by value**, which consumes
  the JavaScript handle; using it afterwards throws `null pointer passed to rust`.
  ([#23](https://github.com/micheltlutz/molt/issues/23))
- The `parallel` feature implies `ssg`. ([#22](https://github.com/micheltlutz/molt/issues/22))

### Security

Output now differs in the cases below, on purpose; each is also a row in the *Output changes*
table of [`MIGRATION.md`](MIGRATION.md).

- **Comments can no longer close early.** `Node::comment("x--->")` used to leave a `-->`
  that ended the comment and let the rest through as markup. ([#2](https://github.com/micheltlutz/molt/issues/2))
- **Tag names are validated.** `Element::new("img src=x onerror=alert(1)")` was written
  verbatim, also from JavaScript through `new WElement(str)`. An element whose tag is not a
  letter followed by letters, digits, `-`, `_`, `.` or `:` is not rendered.
  ([#3](https://github.com/micheltlutz/molt/issues/3))
- **`<` and `>` in attribute values are escaped under raw-text ancestors** (`noscript`,
  `iframe`, `xmp`, `noembed`, `noframes`, `script`, `style`, `plaintext`), where
  `</noscript>` inside an `alt` ended the parent. Elsewhere the byte-for-byte output is
  unchanged. ([#5](https://github.com/micheltlutz/molt/issues/5))
- **`meta_name`, `meta_property`, `meta_charset` and `meta_http_equiv` escape their
  values.** ([#4](https://github.com/micheltlutz/molt/issues/4))
- **`StaticSiteGenerator`:** refuses symlinks on the way, paths that name no file (`""`,
  `.`, `a/`) and Windows drive prefixes; writes through unique temporary files (two pages
  with the same stem used to share one); `copy_asset` no longer deletes before it copies;
  `clean` refuses `.`, the working directory and its ancestors, `$HOME` and top-level
  directories. ([#6](https://github.com/micheltlutz/molt/issues/6),
  [#7](https://github.com/micheltlutz/molt/issues/7),
  [#8](https://github.com/micheltlutz/molt/issues/8))
- **URL policy:** also covers `ping`, `manifest`, `longdesc` and, per candidate, `srcset`;
  `srcdoc` is written empty unless `trusted_url`; on `iframe`, `frame`, `embed` and `object`
  a `data:` URL passes only if it is a raster image. `is_blocked_in(tag, …)` is the new
  tag-aware form. ([#25](https://github.com/micheltlutz/molt/issues/25))
- **XML:** `escape_xml` drops the characters XML 1.0 cannot hold; a sitemap `<loc>` or feed
  `<link>` that is not an absolute `http(s)` URL is left out; `isPermaLink="true"` is written
  only for an `http(s)` guid. ([#27](https://github.com/micheltlutz/molt/issues/27))
- **`RenderOptions::with_max_depth`** drops elements nested deeper than a limit, which is what
  bounds pretty output (quadratic in depth). ([#28](https://github.com/micheltlutz/molt/issues/28))
- **CI and release:** every action pinned to a commit SHA, read-only default token,
  `persist-credentials: false`, job timeouts, and a release that refuses a tag that is not
  on `main` or has no green CI run. ([#29](https://github.com/micheltlutz/molt/issues/29))

### Fixed

- `Document::render`, `accessibility::audit`, `Node::is_empty`, `Clone`, `PartialEq` and
  `Hash` recursed once per level and aborted the process on a deep tree that the renderer
  handled. All are iterative now, tested at 100,000 levels.
  ([#9](https://github.com/micheltlutz/molt/issues/9),
  [#10](https://github.com/micheltlutz/molt/issues/10),
  [#11](https://github.com/micheltlutz/molt/issues/11)) `Debug` is still recursive.
- `SECURITY.md` and the WASM docs described a 256-level limit and a function name that did
  not exist. ([#12](https://github.com/micheltlutz/molt/issues/12))

### Added

- `Markup`, `SsgError`, `ChangeFreq` and `ParseChangeFreqError`.
- `seo::json_ld`, `seo::script_json` and `escape_json_script`: JSON that is safe inside a
  `<script>`, where HTML escaping would corrupt it and no escaping would let `</script>`
  through. WASM `jsonLd`. ([#26](https://github.com/micheltlutz/molt/issues/26))
- `Element::from_static`, `RenderOptions::{indent, with_max_depth}`,
  `core::tags::is_valid_tag_name`, `core::url_policy::{is_http_url, is_blocked_in}`,
  `sitemap::{MAX_URLS, MAX_BYTES, SitemapGenerator::chunks}`.
- Trait impls: `Display` for `Node`, `Element` and `Document` (`{:#}` pretty-prints);
  `Hash`; `Default` for `Document`; `FromIterator` for `Node`; `Extend` for `Element`;
  `From<Vec<Node>>`, `From<Option<T>>` and `From<char>` for `Node`; `Render` for `&T`,
  `Box<T>` and `Option<T>`. ([#17](https://github.com/micheltlutz/molt/issues/17))
- WASM: `WDocument.addSeo`, `WDocument.renderWithOptions`, and on `WElement` `addClasses`,
  `rawChild`, `selfClosing`, `renderWithOptions` and `renderBytes`.
  ([#24](https://github.com/micheltlutz/molt/issues/24))
- `.claude/skills/molt`: a knowledge base for agents (security, Rust practice, performance,
  design patterns, governance, a decision log) whose lessons name the tests that guard them;
  `scripts/check-knowledge-base.sh` checks that those still exist.
- `tests/allocations.rs` pins allocation counts and type sizes; the benchmarks run at
  `opt-level = 3` and no longer time the `Drop`.

### Changed

- Tag names and attribute keys are `Cow<'static, str>` internally; `div()` makes no
  allocation. `Element::new` and `Attribute::new` still take `impl Into<String>`.
  ([#15](https://github.com/micheltlutz/molt/issues/15))
- `html!` formats interpolated values straight into their escaped form: 40% faster to
  build, with the same tree.
- Escapers copy the clean stretches between special characters in one step: prose-like text
  is about twice as fast, and text where every other character needs escaping about 2.8×
  slower (still ~400 MB/s).
- `Attribute::raw` is documented as one of the three escape hatches, with the reason.

- The published crate leaves out development tooling: `rust-toolchain.toml` (it made rustup
  install a wasm target and extra components for anyone building inside the unpacked tarball),
  `AGENTS.md`, `CLAUDE.md`, `clippy.toml`, `rustfmt.toml`, `deny.toml` and `codecov.yml`. The
  tests run from the extracted tarball: 480 pass.
- `core::url_policy::is_http_url` no longer ignores leading whitespace. It is an allow list
  used to decide what a sitemap or feed may link to, and a reader that does not trim would
  read `"\thttps://…"` as a relative path.
- CI builds the documentation the way docs.rs does (nightly, every feature, `--cfg docsrs`).
- **CI now tests the minimum supported Rust version for real.** The `1.85` legs of the test
  matrix had been running on stable: the repository's `rust-toolchain.toml` overrides the
  toolchain the setup action installs. They now set `RUSTUP_TOOLCHAIN` and fail if `rustc` is
  not the version asked for. The claim held (all tests pass on 1.85.1), but nothing had proved it.
- `tests/invariants.rs`: property tests that run the escapers, the URL policy, the tag and
  attribute writers, the XML generators and the static site generator on tens of thousands of
  hostile inputs per run, from a fixed seed, on every platform.

### Not changed, deliberately

`panic = "abort"`, the three HTML/XML escapers, `escape_attribute` leaving `<` and `>` alone
outside raw-text ancestors, and the golden fixtures. Four tests were added after the fact
because they were claimed but missing ([#57](https://github.com/micheltlutz/molt/pull/57)).

## [0.1.0] - 2026-10-17

### Renamed

- **winged-rust is now Molt.** The crate is published as `molt-framework` (`molt` on
  crates.io is an unrelated project) and imported as `molt::`. The WebAssembly files are
  `molt.js` / `molt_bg.wasm`, and the repository moved to
  [micheltlutz/molt](https://github.com/micheltlutz/molt). `WINGED_UPDATE_FIXTURES` is now
  `MOLT_UPDATE_FIXTURES` and `WINGED_WASM_BUDGET_KB` is `MOLT_WASM_BUDGET_KB`. Issue links
  below still point to the winged-rust repository, where those issues live.

### Removed

- The npm package. The `wasm` feature and `scripts/build-wasm.sh` stay; the build now goes
  to `pkg/{web,node,bundler}` and is not published.

### Added

- **URL policy, checked when the tree is written.** `href`, `src`, `action`, `formaction`,
  `poster`, `cite`, `background`, `xlink:href` and `data` render as `#` when the value is a
  `javascript:`, `vbscript:` or `data:text/html` URL. The check decodes character references
  once, so `Attribute::raw("href", "javascript&#58;alert(1)")` is blocked, while a value
  passed through `Attribute::new` keeps its escaped `&amp;`. `Attribute::trusted_url`,
  `Element::trusted_url` and `WElement.trustedUrl` opt out. An attribute name that contains
  a space, quote, `=`, `<`, `>`, `/` or a control character is not emitted.
- `Element::self_closing(true)` closes a non-void tag with `>` or ` />` and drops its
  children, so a self-closing tag does not have to be built as `Node::Raw` (which would
  skip the URL policy).
- `Document::render_to` writes the same bytes as `render_with`, one body section at a time.
  `StaticSiteGenerator::generate` uses it, into the existing temporary file.
- `overflow-checks` in the release profile, `cargo deny`, and a libFuzzer script
  (`scripts/fuzz.sh`) that is outside the pull-request gate. `unwrap` and `expect` are
  denied in library code.

### Changed

- The release workflow verifies (including `cargo publish --dry-run`) in a job with no
  registry token, then publishes from a fresh build with `cargo publish --locked
  --no-verify`, reading the `CARGO_REGISTRY_TOKEN` repository secret. CI runs the same
  dry run on every push.

## [winged-rust 1.0.1] - 2026-09-21

### Added

- **The Winged-Swift test suite is fully ported.** All 183 non-skipped cases across 23
  suites now have a Rust counterpart, each naming the Swift case it came from, and
  `scripts/check-swift-parity.sh` checks those names against the Swift source rather than
  trusting them. It is step 7 of `scripts/verify.sh`, and skips itself when the sibling
  checkout is absent. ([#30](https://github.com/micheltlutz/winged-rust/issues/30))

### Fixed

- `seo::common` emitted `<meta name="keywords" content="">` when given an empty list, where
  Winged-Swift omits the tag. `SeoBuilder` already guarded against it, so the empty tag was
  only reachable by calling `common` directly — the guard now lives in `common`, where both
  entry points get it. Found by porting `SEOTests.testCommonOmitsEmptyKeywords`.

- **Rendering no longer recurses**, so nesting depth is no longer bounded by the stack.
  The writer walks an explicit work stack, and `Element` tears its subtree down the same
  way. A 100,000-level tree renders in both modes and is freed without aborting; output is
  byte-identical to the recursive writer for every test and all four golden fixtures.
  A stack overflow is an abort rather than a catchable panic, so this was a
  denial-of-service vector wherever nesting depth could be influenced by untrusted input.
  ([#33](https://github.com/micheltlutz/winged-rust/issues/33))
- `Render for Element` no longer clones the whole subtree on every render. It built a
  `Node::Element(self.clone())` first, which deep-copied the tree — and `Clone` is itself
  recursive, so a deep tree aborted there before the writer ever saw it.
- `RenderOptions::write_indent` returns immediately for an empty indent instead of looping
  once per level to append nothing. That loop is quadratic in depth: it cost 135 seconds on
  a 100,000-level tree, against 0.08 with the early return.

### Changed

- `Element` implements `Drop`. Its fields are private, so no partial move was possible on
  it; a bare `Node::Fragment` chain with no element in it is still freed recursively,
  because giving `Node` a `Drop` would forbid `match node { Node::Element(e) => e }`.

## [winged-rust 1.0.0] - 2026-09-18

### Added

- **Core engine** — `Node`, `Element`, `Attribute`, the `Render` trait and `RenderOptions`.
  Rendering is buffered: the whole tree writes into one `String`.
- **Three escapers** — `escape_text`, `escape_attribute` and `escape_xml`. Escaping is
  applied once, when content enters the tree.
- **93 HTML elements**, generated from a single `define_elements!` table, plus typed
  constructors for the shapes that carry required arguments (`image`, `iframe_titled`,
  `label_for`, `link_to`, `stylesheet`, `button_typed`, `input_named`, `script_src`).
- **`html!` macro** — nested markup syntax with attributes, `@if` / `@else` and `@for`.
  Expands to the same tree the builder API produces.
- **`Document`** and the **`Layout`** trait.
- **SEO** — `open_graph`, `open_graph_article`, `twitter_card`, `common`, and `SeoBuilder`.
- **Accessibility** — a `Role` enum and `audit`, which reports images without `alt`,
  buttons and links with no accessible name, iframes without a title, and inputs with
  nothing a label can attach to.
- **`sitemap`** and **`feed`** — XML sitemaps, sitemap indexes and RSS 2.0.
- **`ssg`** — `StaticSiteGenerator` with atomic writes, behind `feature = "ssg"`.
- **`parallel`** — `rayon`-backed bulk page generation, behind `feature = "parallel"`.
- **`wasm`** — `wasm-bindgen` bindings wrapping the real tree, behind `feature = "wasm"`.
- **`Node::Comment`** — an HTML comment node, which Winged-Swift does not have. `--` in the
  content is neutralised so a comment cannot close early.
- **Golden-file tests** reproducing all four Winged-Swift fixtures byte for byte, with
  `MOLT_UPDATE_FIXTURES=1` to regenerate.
- **NPM package** — `web`, `nodejs` and `bundler` builds, 20 KB gzipped, with TypeScript
  typings. `npm/smoke.mjs` renders the golden marketing page through WebAssembly and diffs
  it against the same fixture the Rust tests use, so native and WASM output cannot drift
  apart unnoticed.
- **Browser and Node examples**, both runnable with no bundler.
- **`scripts/build-wasm.sh`** — all three targets, with a gzipped size budget enforced in
  CI.
- **`scripts/verify-npm.sh`** — `tsc --noEmit` over the generated typings, then installs a
  packed tarball into a throwaway project rather than linking the workspace, which is what
  catches a wrong `files` allowlist or a broken `exports` map.
- **`scripts/verify.sh`** — one command that is a superset of CI.
- **`scripts/generate-tag-catalog.sh --check`** — documentation drift fails the build.

### Changed from Winged-Swift 2.0.0

Every deliberate difference is listed with its reason in [`PORTING.md`](docs/history/PORTING.md).
The short version:

- `data_attrs` and `aria_attrs` produce deterministic output; the Swift versions iterate a
  `Dictionary` and do not.
- The node tree is `Send + Sync`. Winged-Swift's `ROADMAP.md` lists its tree not being
  `Sendable` as an unresolved 3.0 problem.
- `seo::common` emits the `<title>` it is given. `SEO.common` accepts a title and drops it.
- `StaticSiteGenerator::clean` refuses empty, root and `..`-containing paths, and page
  paths cannot escape the output directory.
- `generate_multiple` reports every failure rather than the first.
- Writes are atomic.
- The process-wide `HTMLTag.xhtmlSelfClosing` switch is not ported; pass
  `RenderOptions::with_xhtml_self_closing` instead.

### Known limitations

- **Rendering depth is bounded by the stack.** The renderer recurses once per nesting
  level. 256 levels is guaranteed and covered by a test — deeper than browsers themselves
  render; around 2,000 levels aborts the process, and a stack overflow is an abort rather
  than a catchable panic. Only reachable when nesting depth can be influenced by untrusted
  input; documented in `SECURITY.md`, the `README`, and on the `Render` trait. Tracked in
  [#33](https://github.com/micheltlutz/winged-rust/issues/33).

### Fixed relative to Winged-Swift

- `Scripts/generate-tag-catalog.sh` matches `public class [A-Za-z]+: HTMLTag`, which rejects
  digits, so `H1`–`H6` are silently missing from its checked-in catalog. The Rust generator
  covers all 93 tags, and a test asserts the headings are present.

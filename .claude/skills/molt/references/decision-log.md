# Decision log

Decisions a future agent could reasonably undo without knowing why. Newest first within each
batch. Format: **decision** — reason — what would change it.

Superseded or rejected options are kept, because "we considered it" is the cheapest thing to
lose.

## Standing constraints (from `docs/plans/2026-10-17-seguranca-e-performance.md`)

- **Three escapers, never one.** Fixtures depend on the differences; the original spec
  (`docs/history/MOLT_SPEC.md` §3.3) is wrong. *Changes if:* the fixtures are regenerated on
  purpose, with a `MIGRATION.md` row.
- **`panic = "abort"` stays in the release profile.** The WASM budget (120 KB gzip) depends on
  it. *Changes if:* the budget is renegotiated; server unwind is the engine's decision.
- **No Strategy/Visitor/Escaper as public traits.** One consumer, frozen API.
- **No attribute sorting, no `Drop` on `Node`.** `Drop` on `Node` would forbid the partial move
  `match node { Node::Element(e) => e }` used by `examples/static_site.rs` and is a 2.0 topic.
- **Rendering configured by value (`RenderOptions`), never globally.**
- **No SIMD, no `mimalloc`, no Markdown rewrite.**

## Batch A — security and correctness

- **Contextual `<` `>` escaping in attributes, not a wider `escape_attribute`** (S4). *Why:*
  keeps the golden fixtures byte-identical everywhere except under raw-text ancestors, where
  the unescaped form is exploitable. *Changes if:* the fixtures are regenerated with the
  stricter escape on purpose, then drop the contextual branch and widen the function.
- **Invalid tag → whole element dropped before the indent** (S2). *Why:* no safe guess for what
  `div><script>` meant; dropping before the indent leaves no blank line in pretty mode. Rust
  API unchanged (no `Result` from `Element::new`), JS API unchanged.
- **WASM did not get a fallible constructor** for S2. *Why:* the writer-level guard already
  covers every path, and a `Result` constructor would be a JS-facing break for no extra safety.
- **Symlink in a path component is refused, not followed** (S5). *Residual:* a link created
  during a build is a race this crate does not close; documented in `SECURITY.md`.
- **`Debug` is hand-written and bounded at 128 levels** (#79, 2.0.0; B4 had left it a recursive
  derive because a deep `{:?}` is a diagnostic nobody reads). *Why:* `assert_eq!` formats both
  trees when it fails, so a diagnostic is exactly where a deep tree arrives, and an abort there
  hides the failure. Recursion is kept, not an explicit stack, because it is bounded by the
  limit and prints the same text as the derive. *What would change it:* a need to see below
  level 128.
- **PR stacking over independent branches** (process). *Why:* two branches editing `node.rs` and
  `SECURITY.md` conflict; a chain tests every tip.

## Batch B — public API

- **`Element::new` / `Attribute::new` keep `impl Into<String>`; the field is `Cow<'static,
  str>`** (A3 diverged from issue #15). *Why:* `Into<Cow<'static, str>>` rejects non-`'static`
  `&str`, a common pattern (`.attr(&key, v)` in loops). Savings come from internal literals
  via `from_static`/`new_static`. *Changes if:* the ergonomics cost is judged acceptable, in
  which case it is a breaking change to take on purpose.
- **`Attribute::raw` stays public** (A2). *Why:* it is one of the three declared hatches, a
  fuzz target uses it, `SECURITY.md` documents it. The docs now say why not to use it.
- **`Render` is not implemented for `Document`** (A5). *Why:* inherent `render()` is pretty,
  the trait's is compact; one name, two meanings.
- **`Hash` is implemented iteratively, not derived** (A5), same reason as `Clone`/`PartialEq`.
- **`Node` is `#[non_exhaustive]`** (A1). *Cost:* every external `match` needs a `_` arm.
  *Why:* `Comment` was added after the port; more variants are plausible.
- **`ChangeFreq` is an enum; `priority` is clamped, not rejected** (A8). *Why:* a clamp keeps
  the builder chainable and the protocol has no value outside 0..1.
- **`SsgError` is hand-written, not `thiserror`** (A7). *Why:* zero runtime dependencies is a
  property of this crate.
- **WASM arguments are by value** (W1), which consumes the JS handle. *Cost:* callers must not
  reuse a handle; documented in the module and README.
- **`parallel` implies `ssg`; `cdylib` stays** (A10). *Why:* `parallel` only parallelises
  `generate_multiple`; wasm-pack needs a `cdylib`. *Cost:* Cargo builds both crate types for a
  project that depends on Molt too, and links a 16.7 KB native `libmolt` nobody loads. Clean
  build of a one-file consumer with and without the `cdylib`, three runs each on Apple
  silicon (2026-12): dev 0.72–0.73 s against 0.68 s after one warm-up run; release
  0.89–0.97 s against 0.84–0.88 s; fat LTO 2.81–2.83 s against 2.45–2.49 s. *Changes if:* the
  third of a second under LTO matters to a real project; the answer then is a separate wasm
  crate, not dropping the type.
- **`stats_alloc` as a dev-dependency** (P0). *Why:* `unsafe_code = "forbid"` also covers
  tests, so a counting allocator cannot live in the repo. *Needs:* a licence check by
  `cargo-deny` in CI.

## Batch C — performance

- **Escapers copy clean runs (`push_str`)** (P4, PR #56) — accepted despite a 2.8× slowdown on
  adversarial (50% special) input, because prose-like input is 2× faster and the worst case is
  still ~400 MB/s. *Reverts cleanly:* the change is one commit. *Changes if:* the owner
  prefers a flat worst case.
- **Generic `impl Fn` entity tables, not `fn` pointers** — the pointer form is not inlined.
- **`html!` formats `Display` through a `fmt::Write` that escapes** (`TextWriter`,
  `AttributeWriter`), the key is borrowed, and a text-only element moves its text (PR #59).
  *Why:* rule 9 says `html!` is sugar over the builder, yet it cost 1.8× because of three
  intermediate copies. The tree it produces is unchanged. *Invariant to keep:* escaping each
  piece a `Display` writes equals escaping the whole, because escaping is per character.
- **`[profile.bench] opt-level = 3`**, release stays `z` for WASM.
- **`Node::Element(Box<Element>)` was not done** (P8, #37). *Measured:* `Node` and `Element` are
  104 bytes, `Attribute` 56. *Why not:* a text node would shrink to ~32 bytes but every element
  child costs one more allocation, and the enum's public shape changes. *Guard:* `size_of`
  ceilings in `tests/allocations.rs`. *Changes if:* a benchmark shows memory pressure from
  text-heavy trees.
- **No `DropIfEmpty` skipping for `Element`** (P6, #35). *Why:* since S2 an element with an
  invalid tag renders empty, and the rollback keeps pretty mode free of blank lines.
- **No cached attribute-validity flags** (P5, #34), **no O(depth) work stack** (P7, #36),
  **no larger initial stack** (P9, #38): each analysed or measured with no win, recorded on its
  issue.

## Standing policy: unsafe output is fixed, not preserved

(Owner's decision, after batch D.) Molt began as a port of a Swift library that is to be
discontinued after Molt 1.0.0, and it is now the reference for its own behaviour. The four
golden fixtures pin the output of valid input. Where behaviour is unsafe or wrong, fix it
instead of keeping an old output for its own sake. A change that alters output is complete
with a test asserting the rendered string, an entry in `CHANGELOG.md` (*Security*, *Fixed* or
*Breaking*) and a row in `MIGRATION.md`'s *Output changes* table. The history of what the
port found, and where it was reported, is in `docs/history/`. *Examples:* `isPermaLink`,
`data:` in frames, `srcdoc`, contextual `<` `>` escaping.

## Batch D — security hardening

- **The URL policy takes the element's tag** (S7). `is_blocked_in(tag, key, value)`, with
  `is_blocked` kept tag-free. *Why:* `data:image/svg+xml` is inert on `<img>` and runs script in
  `iframe`/`frame`/`embed`/`object`. Before this, only `data:text/html` was blocked (`CHANGELOG.md`, *Security*).
- **`srcdoc` is written empty unless `trusted_url`** (S7), not replaced by `#`.
- **`meta refresh` is not checked** (S7): the HTML spec makes browsers ignore `javascript:`
  there. *Changes if:* a browser is found to honour it.
- **`escape_json_script` is a fourth escaper and does not validate** (S8). *Why:* HTML escaping
  corrupts JSON; validating needs a parser dependency this crate does not have.
- **A non-`http(s)` sitemap `loc` or feed `link` is omitted, not repaired** (S9), and
  `isPermaLink` is `true` only for an `http(s)` guid. (`CHANGELOG.md`, *Security*).
  Sitemap limits are exposed (`MAX_URLS`, `MAX_BYTES`, `chunks`) rather
  than enforced by silent truncation.
- **`RenderOptions::indent` is private; `max_depth` is opt-in** (S10). *Why:* the indent is
  written on every line; a depth bound is what limits O(depth²) output. The depth counter
  exists only in the `LIMITED` monomorphisation (zero cost otherwise).
- **Actions pinned by SHA; the release gates on `main` and green CI; publishing uses
  Trusted Publishing** (S11). *Why:* a long-lived registry token in a repository secret can
  publish any version from anywhere it leaks to; an OIDC exchange yields a token bound to this
  repository, workflow file and environment, alive for one job. The crates.io registration
  (owner-only) had to exist before the workflow changed, or the next release would have failed;
  it was done first, then the workflow (#77). 1.0.1 was the first release through that path;
  the old secret was then deleted and crates.io set to require Trusted Publishing. Required
  reviewers on the `release` environment were tried on 1.0.1 and removed: a solo maintainer
  approving their own deployment is a click, not a review.

## The review of 2.0.1 (2.0.2)

- **A comment under a raw-text ancestor is dropped, not escaped.** *Why:* raw text has no
  comment and no escape: in `<script>` an `&lt;` is those four characters. Drop, never repair.
  *Changes if:* never for these elements; a new node kind gets its own answer (L46).
- **Only the raw-text set ignores ASCII case; `is_void` and `is_whitespace_sensitive` match
  lower case, as they did.** *Why:* an upper-case raw-text tag the writer takes for an ordinary
  element is a script that runs (L46), so that lookup compares as the parser does. The other
  two decide shape, not safety: `Element::new("IMG")` is written `<IMG></IMG>` and a `<PRE>`
  is indented inside, wrong markup that runs nothing (the breakout property in
  `tests/invariants.rs` builds its trees with `IMG` and `Br`). The tag is written as the
  caller spelled it either way: lower-casing on entry would change every SVG tag in camel
  case (`linearGradient`, `foreignObject`). *Rejected:* all three sets, written and measured
  first. It made `Element::new("Link").text("Home")`, an ordinary element in 2.0.1, a void one
  whose text is dropped: content lost in a patch release, and no script stopped by it. Its 12
  to 20% on the wide benchmarks was the scan that replaced `is_void`'s binary search, not the
  case folding; that scan alone was applied in 2.1.0 (the numbers are in
  `performance.md`). *Changes if:* a minor release decides that `IMG` is `img`, with its row
  in `MIGRATION.md`.
- **A raw-text tag marked `self_closing` gets its closing tag; any other non-void tag keeps the
  void shape.** *Why:* an unclosed `<div>` changes nesting, an unclosed `<iframe>` or `<script>`
  takes the rest of the page as text and makes every later attribute value a way out.
  *Changes if:* a major version stops accepting `self_closing` on a non-void tag.
- **`copy_asset` checks that its temporary name is free instead of claiming it.** *Why:* the
  two ways of claiming it were measured on APFS and refused. A `create_new` file filled by
  `io::copy` gives up the clone `fs::copy` makes: a 200 MiB asset went from 0.18 ms to 141 ms
  (213 ms on the external volume), and takes real disk space. A directory made for each copy
  keeps the clone and costs `mkdir` and `rmdir`: 1,000 small assets went from 150 to 262 ms.
  The check costs one `lstat` (150 to 153–155 ms) and closes what `SECURITY.md` promises, a
  link that is there before the build. It is not atomic with the copy, like the link check in
  `resolve`, and `SECURITY.md` says a link made while a build runs is not closed. *Changes
  if:* `std` gains an exclusive clone, or the threat model takes in a writer racing the
  build, in which case `resolve` has to change with it.
- **The marker is left only in a directory that was missing or empty, and the generator keeps
  no state about it.** *Why:* L47. The question costs one `lstat` once the marker exists;
  caching the answer in `StaticSiteGenerator` would make a `Clone` value carry a fact about the
  disk that another process can change. A directory that holds only a sub-directory, or
  only a `.DS_Store`, is not claimed either: telling whose the entries are would cost a
  listing on every write into an unmarked directory and still be a guess, and the refusal
  deletes nothing. *Changes if:* a build has to adopt a directory in code, which would be a
  new `pub` method and the owner's call.
- **The marker's name is refused as a path, in every spelling a filesystem folds into it.**
  *Why:* L49. The comparison is wider than `==` because the name that reaches the disk is
  the filesystem's: case on APFS and NTFS, the zero-width and directional marks on HFS+
  (both run on a disk image), trailing dots and spaces and `name:stream` on Windows (by
  rule, not run). *Rejected:* checking the marker's content, which `copy_dir` of a directory
  Molt built satisfies; and looking for a marker that appeared after a write, whose undo
  cannot be atomic. *Changes if:* the proof moves out of the directory it speaks for.
- **SVG animation values are checked whatever `attributeName` says.** *Why:* the writer sees
  one attribute at a time; reading the element's other attributes would make the policy depend
  on their order and on how the name's value is spelled. No legitimate animation value is a
  script URL. `meta refresh` stays unchecked for the reason given under batch D.
- **Only the named references the comparisons turn on are decoded** (`colon`, `sol`, `comma`,
  `semi`, `Tab`, `NewLine`), not the whole HTML table. *Why:* the blocked prefixes are letters,
  `:` and `/`, the one named reference that gives ASCII letters is `&fjlig;` (`fj`, in none of
  them), and the raster list matches whole media types, so an undecoded reference fails
  closed. *Changes if:* a comparison is added that turns on
  another character.
- **A `Markup` moved from a `Node::Comment` into a `Node::Text` is documented, not prevented.**
  *Why:* the two fixes that prevent it were weighed and left for a major version. A kind tag
  in `Markup` puts a branch on every text write, and its cost in the size of a node was not
  measured, for code a caller has to write on purpose; escaping comment content as text
  breaks conditional comments
  (`<!--[if mso]>` in HTML for e-mail). `SECURITY.md` and the type's rustdoc say it, and name
  the grep (`Node::Text(`, `Node::Raw(`). *Changes if:* a major version gives the three
  variants three payload types.

## The review before 2.1.0

- **The marker question is asked twice, not moved.** `prepare` asks whether the output
  directory is missing or empty, makes it, and asks again before it leaves the marker. *Why:*
  through a component that does not exist yet (`site/../public`) the system answers "not
  found" for a directory that is there and full, and making the path then makes it name that
  directory (L50). The first question is kept because it is what every later write pays: one
  `lstat` that finds the marker. *Rejected:* refusing `..` in the output directory (a relative
  `../dist` is an ordinary way to write next to a project) and resolving the path by hand
  (a second, home-made `canonicalize`). *Known cost:* when the component that does not exist
  is below the directory itself (`fresh/x/..`), making the path makes `x` inside it, the
  second question finds the directory not empty, and no marker is left even though Molt made
  it: `clean()` refuses a directory it could have taken. That errs to the safe side and has a
  plain fix (name the directory without the detour), so it stays. *Changes if:* a build tool
  is shown to hand Molt such a path.
- **On an SVG `<use>` every `data:` URL is blocked, with no raster exception.** *Why:* `<use>`
  copies the element its URL names into the page's own tree, so a handler in it is a handler
  of the page, and nothing a `<use>` can refer to is a raster image. Chromium stopped loading
  `data:` there; the rule is for the engines that still do. *Changes if:* never; `trusted_url`
  is the way to write one you made.
- **An SVG animation is the second way into that `href`, and is checked as one.** In `values`,
  `to`, `from` and `by` of `set` and the `animate…` elements a `data:` URL is blocked unless
  it is exactly a raster image. *Why:* `<set attributeName="href" to="data:…">` inside a
  `<use>`, or beside it with its own `href` pointing at it, writes the URL where the rule
  above would have refused it (L46: every spelling of a context rule). The raster exception
  exists here and not on `<use>` because the writer cannot see the target, and an animated
  `<image href>` that swaps one bitmap for another is an ordinary thing to write. *Not done:*
  an XLink prefix other than `xlink:` (`xl:href` with its own `xmlns`). It means something
  only in a page served as XML, where any prefix can be bound and the writer cannot see the
  binding; in HTML the parser knows `xlink:href` alone.
- **A `data:` document in `href`, `action` or `formaction` is still written**, `text/html`
  aside. *Why:* as a top-level navigation the browser refuses it, and in a frame it runs in an
  origin of its own, which is what a link to the author's own site does too, and that link is
  allowed. Blocking by media type would also stop `<a download href="data:image/svg+xml,…">`.
  The sentence in `SECURITY.md` that gave only the top-level reason was wrong about frames and
  now says both. *Changes if:* a browser is shown to give such a document the page's origin.
- **`csp_hash` follows the parser for line endings and for nothing else.** A CR LF and a lone
  CR are hashed as one LF. *Why:* the browser hashes the text it parsed, and the parser has
  normalised the line endings by then; a script kept in a file with CRLF got a hash the
  browser refused. *Not done:* U+0000, which the parser replaces with U+FFFD in script data:
  read in the specification, run in no browser, and no script has one.
- **The feed's self link can be said (`RssGenerator::self_link`); the guess stays the
  default.** *Why:* `{link}/feed.xml` is right for the usual site and wrong for a feed saved
  anywhere else, and removing the default would drop the element from every feed that relies
  on it. A value that is not `http(s)` is left out and not replaced by the guess: drop, never
  repair.
- **An Open Graph or Twitter tag with nothing to say is not written, and the guard is in the
  functions.** `open_graph` and `twitter_card` leave out `og:image`, `og:url` and
  `twitter:image` when the value is empty, as `common` already left out `keywords`. *Why:*
  `SeoBuilder` passed `""` for an image or a URL nobody set, and `content=""` gives the empty
  string as the address. In the functions and not in the builder, so that the two ways in
  agree. *Known cost:* the list they return is shorter by one for each, which code that counts
  the tags or indexes them sees (`MIGRATION.md` says so). The tags that describe the image
  (`og:image:width`, `og:image:height`, `og:image:alt`, `twitter:image:alt`) go with it: in
  Open Graph a structured property belongs to the `og:image` before it, and without one they
  describe nothing. *Rejected:* `Option<&str>`
  parameters, which would say it in the type and break every caller in a minor version.
  *Changes if:* a major version, where the parameters can become `Option`.
- **`script_deferred` is a helper and `defer` is not made the default of `script_src`.**
  *Why:* a script that must run before the page is read (a theme switch) is written with
  `script_src` today, and changing what it writes would move it to after the parse on every
  site that upgrades. No `script_async` either: `bool_attr("async")` says it, and the helper
  exists for the choice that is right for most scripts, not for each attribute.
- **An output change that is neither a security fix nor a break is entered under *Fixed*.**
  `AGENTS.md` and `golden-fixtures.md` named *Security* and *Breaking* only, and 2.0.2 had
  already put a `csp_hash` correction under *Fixed*; the rule now names all three. *Why:* a
  wrong self link in a feed is a bug, and calling its correction a break in a minor version
  says something false about semver. What makes the change findable is unchanged: the test,
  the changelog entry and the *Output changes* row.

## The accessibility audit (2.1.0)

- **New rules go to `audit_document`; `audit` keeps its five.** *Why:* `debug_assert_accessible`
  is built on `audit`, so a rule added there stops a debug build that passed the day before, on
  a tree nobody changed. A rule that an existing check got wrong is another matter: it is fixed
  in place, in a minor version, and the changelog lists what is newly reported. Most of the new
  rules could not live in `audit` anyway: a subtree does not know the page's language, or
  whether a `<label for>` exists. *Rejected:* a configurable rule set (`AuditOptions` with a
  list to skip): `A11yIssue::rule` lets the caller filter the result, which needs no new type.
  *Changes if:* a major version, where `audit` and `debug_assert_accessible` can take the
  subtree share of the page rules (an empty heading, a `<select>` with no label).
- **What the audit cannot read counts as content.** A `Node::Raw` that is not blank and a
  custom element give their parent an accessible name. *Why:* the audit reads a tree, and
  those two show what only a parser or a script knows; a false alarm on every icon component
  teaches people to switch the assertion off. *Changes if:* never for `Raw`; a custom element
  could be asked for an `aria-label` if a real project wants the stricter reading. A `<slot>`
  is taken the same way: what fills it is on the page that uses the component.
- **On a page with raw markup the rules that say "it is not on the page" stand down.** A
  reference is not reported as broken, a field with an `id` is taken to have its label, and raw
  markup in the `<head>` is taken to hold the title. Raw means a `Node::Raw` or a `raw_text`
  with a `<` in it, outside the elements the parser reads as text (a `<` in a script starts
  no element). *Why:* a page whose body is rendered Markdown keeps its headings and their ids
  in raw markup, and an audit that calls every link to them broken is switched off. *Rejected:*
  looking for the id in the raw text. As a substring search it is quadratic in a page with
  many unresolved references, and as a lexer of `id=` it is a second, approximate HTML parser.
  *Changes if:* a project with raw bodies asks for these rules; the lexer is then the way,
  with its limits written down.
- **The audit reads the page that is written, in both of its passes.** Nothing under an unsafe
  tag name and nothing inside a void or a self-closing element is read, because the writer
  drops it; the index of ids and the walk share the two predicates. *Why:* the first version
  indexed with `Element::descendants`, which is a search of the tree and descends where the
  writer does not, so a `<label>` inside an `<img>` labelled a field on a page that had no
  such label.
- **`aria-hidden="true"` switches off the name rules, and only those.** A link, a button or a
  heading under it, or carrying it, is not asked for a name; an `<img>` still needs its `alt`
  attribute and a field its label. *Why:* a second link to the same place, hidden from
  assistive technology and taken out of the tab order, is a pattern 2.0.2 accepted (by
  accident: any child counted as a name) and is right. The defect next to it, a hidden
  element the keyboard still stops on, has its own rule (next entry).
- **`hidden-focus` is asked of the outermost element that carries `aria-hidden="true"`, never
  of what is under one.** A link with `href`, a button, a field, or anything with a `tabindex`
  of 0 or more is reported when it carries the attribute, nothing around it does (`<html>`
  included), and it can be reached: not `disabled`, by itself or by a `<fieldset>` around it,
  not `tabindex="-1"`, no `hidden` or `inert` on it or around it. *Why:* the first version
  reported every focusable descendant of a hidden element, which is every closed dialog and
  off-canvas menu written the usual way (`aria-hidden="true"` on the container, `display:
  none` in the style sheet until a script opens it). The audit reads a tree and no style
  sheet, and a rule that is wrong on each of those is switched off. On the element itself the
  same doubt is rare, and the finding is the common real one: a second link made for the eye
  and left in the tab order. *Not chased:* a `<summary>`, an `<iframe>`, `contenteditable` and
  media controls, each focusable only in a context the rule would have to reconstruct; and the
  controls in the first `<legend>` of a disabled fieldset, which stay enabled and are taken
  here for disabled. What a `<template>` holds is reported: it is the markup a script will
  put on the page. `tabindex` is read as HTML reads an integer (`3px` is 3, `-0` is 0), since
  a guess there is a false alarm or a miss, and a number too large for 32 bits is taken as no
  number: what the engines do with one was not run in a browser, and that reading is the one
  that reports less.
  *Changes if:* the audit is ever given the style sheet; or a project asks for the descendants
  and accepts saying which containers are really closed.
- **A `title` on a descendant names the element around it**, as the accessible-name
  computation has it, and text in a `<style>`, a `<script>` or a `<template>` does not, since
  no one is shown it.
- **The name of an element is collected on the way out of the walk, not asked of it on the way
  in.** *Why:* asking each link whether anything below it is text walks its subtree again,
  which is quadratic in a chain of nested links and is the shape a hostile tree takes
  (`auditing_a_chain_of_nameless_links_reports_each_one`). The price is that issues are found in
  post-order and sorted back into document order at the end.

## Repository layout for agents (2026-10-20)

- **`AGENTS.md` is the map; the rules live in `.claude/rules/`, one file per topic, scoped
  with `paths:`.** *Why:* `AGENTS.md` loads in every session, so everything in it costs
  context whether or not the task needs it, while a rule scoped to `src/wasm.rs` is read only
  when that file is touched. The twelve one-line rules stay in `AGENTS.md`, numbered as
  before, because the lessons, `src/macros.rs` and the governance notes cite them by number.
  *Rejected:* the full text in both places (it would drift) and dropping the numbered list
  (it would orphan every "rule 11" reference). *Changes if:* Claude Code stops loading
  `.claude/rules/`; the files then move back under `AGENTS.md` headings.
- **Commands are thin procedures over the rules; agents are read-only reviewers.** `/verify`,
  `/add-element`, `/fix-bug`, `/review`, `/security-audit`, `/golden`, `/lesson` and
  `/release` encode recipes that used to be prose in `AGENTS.md`, and none performs an
  outward-facing action: `/release` stops before the tag, `/golden` never regenerates. The
  three agents (`code-reviewer`, `security-auditor`, `api-reviewer`) cannot write, so a
  finding is always relayed and verified, never applied unseen. *Why:* the autonomy table in
  [`agent-governance.md`](agent-governance.md) says those actions need a yes each time.
- **`check-knowledge-base.sh` guards the layout too:** links under `.claude/`, every rule's
  `paths:` against `git ls-files`, and the tables in `AGENTS.md`. *Why:* a rule whose glob
  matches nothing never loads, and a command missing from the map is one nobody is told
  about. Both are the quiet rot the guard lines already prevent for lessons.

## Open decisions (not taken yet)

- Whether an RSS `<description>` is text or HTML. Today it is escaped for XML only, and a
  reader reads it as HTML, so it is markup by contract and text from a visitor has to be
  escaped by the caller (`RssItem` documents it). Making it text (escape as text, then as
  XML) is the safe default and the one the rest of the crate takes, but it changes the
  bytes of every description with `<`, `>` or `&` in it, the `feed.xml` fixture included,
  and takes markup away from feeds that send it on purpose: it needs a second, explicit
  way to pass HTML, and a major or a loudly announced minor version.
- Whether `Box<Element>` inside `Node` is worth a visible change to the public enum (needs a
  `size_of` measurement first).
- A safe JSON-LD helper (#26) versus documenting `raw_text` as unsafe for `<script>`.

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
with a test asserting the rendered string, an entry in `CHANGELOG.md` (*Security* or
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
  case folding; that scan alone is a candidate for its own change (the numbers are in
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

- Whether `Box<Element>` inside `Node` is worth a visible change to the public enum (needs a
  `size_of` measurement first).
- A safe JSON-LD helper (#26) versus documenting `raw_text` as unsafe for `<script>`.

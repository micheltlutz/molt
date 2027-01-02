# Lessons learned

What the 1.0 hardening batches taught, written so the next agent does not pay for it again.
Each lesson is **symptom → cause → rule → guard**. The guard is the test or file that fails if
the lesson is forgotten; `scripts/check-knowledge-base.sh` verifies the guards still exist.

Issue numbers are `micheltlutz/molt` issues; PR numbers are the pull requests that closed them.

Batch A = correctness and security (S1–S6, B1–B5). Batch B = the public API before 1.0 (A1–A10,
W1–W2). Batch C = performance, measured (P0 onward). Batch D = the remaining security work
(S7–S11).

---

## Batch A — Security and correctness

### L1. One `replace` is not a sanitizer

- **Symptom.** `Node::comment("x--->")` produced `x- -->`, which still closed the comment, and
  everything after it became markup. (#2, PR #44)
- **Cause.** `replace("--", "- -")` makes one non-overlapping pass. Overlapping matches (`---`)
  and a trailing `-` survive it.
- **Rule.** A neutraliser must be proved against the *output*, not the pattern. Walk the
  characters and fix the invariant ("no two adjacent hyphens, none at the end"), then test the
  hostile inputs: `--->`, `--!>`, a trailing `-`, runs of hyphens.
- **Guard.** `a_comment_survives_runs_of_hyphens_and_bang_closers`

### L2. Names are an injection surface, not only values

- **Symptom.** `Element::new("img src=x onerror=alert(1)")` and `"div><script>…"` were written
  verbatim between `<` and `>`, also reachable from JavaScript through `new WElement(str)`.
  Attribute names were already checked; tag names were not. (#3, PR #45)
- **Cause.** Validation was applied where the author thought of it, not at every place a
  string becomes markup.
- **Rule.** List every place a caller's string reaches the output (value, attribute name, tag
  name, comment body, indent string, XML text, file path) and decide for each how it is made
  safe. Validate **at write time** so no construction path can bypass it. Drop the whole
  offending element rather than guess a repair; drop it **before** writing the indent so
  pretty mode leaves no blank line.
- **Guard.** `an_unsafe_tag_name_renders_nothing`, `custom_and_namespaced_tags_still_render`

### L3. The same character is safe or fatal depending on its ancestor

- **Symptom.** `noscript().child(img().attr("alt", "</noscript><img src=x onerror=…>"))` ended
  the `<noscript>` early. `escape_attribute` leaves `<` `>` alone because they cannot end a
  quoted value, and the golden fixtures depend on that. (#5, PR #46)
- **Cause.** Under a raw-text ancestor (`noscript`, `iframe`, `xmp`, `noembed`, `noframes`,
  `script`, `style`, `plaintext`; `textarea` and `title` since L46) the parser is not reading
  attributes at all; the first `</tag>` ends the element wherever it appears.
- **Rule.** When a fixture constraint forbids the safe escape everywhere, make it **contextual**:
  the writer keeps a counter of enclosing raw-text elements and escapes `<` `>` only there.
  Do not widen `escape_attribute`; do record the contextual rule in `SECURITY.md`.
  An element's *own* attributes are read before raw-text mode starts and stay plain.
- **Guard.** `angle_brackets_in_attributes_are_escaped_only_under_raw_text_parents`,
  `the_raw_text_escape_covers_deep_descendants_and_ends_with_the_parent`

### L4. A `pub` helper taking `&str` must escape, whatever the original did

- **Symptom.** `meta_name("a\"><script>…", "v")` broke out of its attribute. The original
  helper inserted those names unescaped because its callers pass literals. (#4, PR #47)
- **Rule.** Fixture parity is about *output for valid input*. A `pub` function is called by
  people who are not the original author; assume `&str` is hostile. Legitimate values are
  unchanged by escaping, so the fixtures cost nothing.
- **Guard.** `a_hostile_meta_name_cannot_break_out_of_its_attribute`

### L5. Filesystem paths: five traps in one module

(#6, #7, #8, PR #48)

1. `Path::new(".").parent()` is `Some("")`, not `None`. A root check built on `parent()` let
   `clean(".")` delete the working directory.
2. `Path::with_extension` **replaces** the extension. `index.html` and `index.xml` both became
   `index.tmp`, and two pages written in parallel shared one file.
3. A lexical check (`..`, absolute) does not see a symlink already inside the output directory.
4. `C:foo` has no `..` and is not absolute on Unix-style checks, but `join` with a Windows
   prefix replaces the base.
5. `delete-then-copy` leaves nothing if the copy fails.

**Rules.** Accept only `Component::Normal` and `CurDir`; require a file name; refuse existing
symlink components with `symlink_metadata`. Temporary files are `.{name}.molt-{pid}-{n}.tmp`
opened with `create_new(true)`. Atomic = write beside, then `rename`. Keep the destructive
guard a **pure function** (`guard_destructive_path` only reads the disk) so tests can call it
with `"."`, the cwd and `$HOME` without any risk. **Never** write a test that calls
`clean(".")` against the real working directory. State the residual race honestly: a symlink
created *during* the build is not closed.

- **Guard.** `the_clean_guard_refuses_the_working_directory_and_what_contains_it`,
  `pages_with_the_same_stem_do_not_share_a_temporary_file`,
  `a_symlink_inside_the_output_directory_is_not_followed`,
  `a_failed_asset_copy_keeps_the_previous_file`, `a_path_that_does_not_name_a_file_is_rejected`

### L6. A stack overflow is an abort, and `derive` recurses

- **Symptom.** The renderer handled a 100,000-level tree, but `Document::render` aborted the
  process on the same tree, as did `accessibility::audit`, `.clone()` and `assert_eq!`.
  (#9, #10, #11, PR #49)
- **Cause.** Rust's stack overflow is `SIGABRT`, not a panic: `catch_unwind` cannot save you.
  `#[derive(Clone, PartialEq, Debug, Hash)]` on a recursive type emits one frame per level.
  `Document::root()` cloned head and body before writing.
- **Rule.** Any function that visits every node uses an explicit `Vec` stack (see `Step` in
  `src/core/node.rs`, `clone_tree`/`trees_equal`/`hash_tree` in `src/core/element.rs`). `Drop`
  must be iterative too (`impl Drop for Element`). Write `Clone`, `PartialEq`, `Eq`, `Hash`
  by hand for the tree types. `Debug` was left derived and recursive at first (it still
  aborted `assert_eq!`); since #79 it is hand-written and stops at 128 levels with `...`.
- **Test rule.** In a deep-tree test prefer `assert!(a == b)` to `assert_eq!`. On failure
  `assert_eq!` formats both trees, which used to overflow in the very case under test and now
  panics with a bounded message. Clippy's `manual_assert_eq` objects; allow it with a comment
  saying why.
- **Guard.** `cloning_and_comparing_a_very_deep_tree_does_not_abort`,
  `cloning_and_comparing_deep_fragments_does_not_abort`,
  `a_document_with_a_very_deep_body_renders_in_both_modes`,
  `auditing_a_very_deep_tree_does_not_abort`, `hashing_a_very_deep_tree_does_not_abort`,
  `displaying_a_very_deep_tree_does_not_abort`, `formatting_a_very_deep_tree_with_debug_does_not_abort`,
  `debug_of_a_very_deep_tree_fits_in_a_small_stack`,
  `a_failing_assert_eq_on_deep_trees_panics_instead_of_aborting`,
  `debug_writes_what_the_derive_wrote`

### L7. Replace a clone with a borrow, then prove the bytes did not move

- **Symptom/fix.** `Document::render_with` now writes `<html>` around *borrowed* head and body
  (`write_document_root` in `src/core/node.rs`) instead of cloning them.
- **Rule.** When you rewrite a code path for safety or speed, keep the old path alive *in the
  test* as the oracle and compare outputs over a matrix (here 7 documents × 4 option sets,
  including a whitespace-sensitive body, an invalid head tag and a self-closing body).
  "The golden fixtures still pass" is necessary and not sufficient; they exercise few shapes.
- **Guard.** `rendering_matches_the_cloned_root_tree_byte_for_byte`

### L8. Say in the docs only what you ran

Several claims in this repo were wrong until someone checked: `SECURITY.md` said "a documented
256 levels" while the code and tests guaranteed 100,000, and the `wasm.rs` docs named a
function `wElement` that does not exist. (#12) Run the example, read the generated `.d.ts`,
execute the claim. Doc examples are compiled by `cargo test --doc`; JavaScript claims are not,
so run them (see L12).

---

## Batch B — The public API before 1.0

Semver debt is cheapest before 1.0. Each item below is a decision you cannot take back later.

### L9. Hygiene checklist for a `pub` item

(A1, A4, A6, A9 — PRs #50, #51)

- **`#[non_exhaustive]`** on every `pub enum` you may extend and every `pub`-field struct you
  may add a field to. First make sure each has a constructor or builder, because the attribute
  forbids struct literals and `..Default::default()` outside the crate. Inside the crate,
  literals still work.
- **No array length in a public type.** `pub const VOID_TAGS: [&str; 13]` made "add a tag" a
  semver break; `&[&str]` does not.
- **Do not give two traits a method of the same name.** `Layout::render` collided with
  `Render::render`; a type implementing both could not call either. It is `wrap` now.
- **Return `Cow<'_, str>` from escapers.** Clean input comes back borrowed; changing the
  return type later is breaking.
- **Closed set of strings → enum.** `changefreq: Option<String>` accepted `"weakly"`, which
  crawlers ignore silently. `ChangeFreq` has `FromStr` and `Display`. Numeric ranges are
  clamped in the builder *and* re-checked at render time, because the field is `pub`.
- **Two paths to one item are both API.** `molt::core::Element` and
  `molt::core::element::Element`. Say so in the module docs.
- **Guard.** `a_change_frequency_round_trips_through_text`,
  `a_priority_outside_the_range_is_clamped_and_a_non_number_is_left_out`,
  `clean_input_is_returned_without_allocating`

### L10. Errors: an enum with a source, convertible to `io::Error`

(A7, PR #53)

`io::Error::other(format!(…))` flattened every failure into a string. `SsgError` has
`InvalidPath`, `UnsafeCleanTarget`, `Io { path, source }` and `Pages(Vec<(String, SsgError)>)`.
It implements `std::error::Error` by hand with `source()` (no `thiserror`: zero new
dependencies), is `#[non_exhaustive]`, and converts into `io::Error` keeping `InvalidInput`
for the two refusals, so `?` still works in functions returning `io::Result`. A bulk
operation returns **every** failure as data, never only the first.

- **Guard.** `each_failure_has_its_own_variant_and_converts_to_an_io_error`,
  `generate_multiple_reports_every_failure_not_just_the_first`

### L11. Make the bad call not compile

(A2, PR #52)

`Node::Text(String)` was `pub`, so `Node::Text("<script>".into())` bypassed the "escape once"
guarantee. `Markup` is a newtype with **no public constructor**; `Node::text` escapes,
`Node::comment` neutralises, `Node::raw` is the greppable hatch. A `compile_fail` doctest
proves the bad call stays impossible. Once the type enforces the invariant, delete the
runtime re-check that used to guard it.

- **Guard.** `src/core/node.rs`, `a_comment_survives_runs_of_hyphens_and_bang_closers`

### L12. wasm-bindgen: by value consumes, by reference clones

(W1, W2, PR #54)

- A method taking `&WElement` forces a deep clone of the subtree. That made building a page
  quadratic in depth, overflowed the wasm stack on deep trees, and left the original handle
  alive and independent, so a later change to it was silently not in the page. Take the
  argument **by value**; wasm-bindgen then moves it.
- Verified in Node: a handle used after it was moved throws `null pointer passed to rust`,
  for the receiver and for a passed child alike. Document it in the module and the README.
- Clippy `needless_pass_by_value` will object when a by-value argument is only borrowed
  (`add_seo`). That is intentional there: only a by-value argument invalidates the JS handle.
  Allow it with that sentence as the comment.
- Run real tests, not just `cargo check`: `wasm-pack test --node -- --features wasm` ran 15
  tests. Build the package with `scripts/build-wasm.sh`'s flags to try JavaScript claims.
  Cargo flags go **after** `--`: `wasm-pack build --release --target nodejs … -- --features
  wasm`. Put `--features wasm` before the `--` and wasm-pack rejects it.
- **Guard.** `tests/wasm.rs`, `src/wasm.rs`

### L13. Deviating from an issue is fine when you can say why

A3 asked for `Element::new(impl Into<Cow<'static, str>>)`. That would break
`.attr(&runtime_key, v)` with any non-`'static` `&str`, a common pattern in loops. The field is
a `Cow` but the public constructors keep `impl Into<String>`; the saving comes from internal
literals via `Element::from_static`/`Attribute::new_static`. Write such a deviation in the PR
body and in [`decision-log.md`](decision-log.md), so the reviewer decides with the reason in
hand. Likewise `Attribute::raw` stayed public (a declared escape hatch used by a fuzz target)
and `Render` was not implemented for `Document` (its inherent `render()` is pretty, the
trait's is compact: one name, two meanings).

- **Guard.** `src/core/element.rs`, `decision-log.md`

---

## Batch C — Performance

### L14. The benchmark profile can measure the wrong build

- `cargo bench` inherits `[profile.release]`, whose `opt-level = "z"` serves the WASM size
  budget. Benchmarks ran size-optimised code. `[profile.bench] opt-level = 3` fixes it.
- `iter_batched` hands the routine its input by value, so dropping a 10,000-node tree was
  timed. Use `iter_batched_ref`.
- `Throughput::Bytes` turns a time into MiB/s, which survives changing the workload size.
- **Guard.** `Cargo.toml`, `benches/render.rs`

### L15. Count allocations; do not argue about them

`tests/allocations.rs` pins how many allocations plus reallocations hot operations make, with
`stats_alloc`. Ceilings start at the measured value and only go down. It is a **single**
`#[test]` because the allocator counts globally and a second test thread would pollute the
figure. `stats_alloc` is a dev-dependency because `unsafe_code = "forbid"` also covers tests,
so a counting allocator cannot be written in the repo. Without this test, the claim "removes
~5 allocations per element" in an issue could not be checked; it still has to be measured.

- **One `#[test]` is not enough: take the minimum of several runs.** The harness has threads
  of its own. libtest's main thread prints and receives events while the test runs and
  allocates when it does, so `div()` was once measured at "2 allocations, budget 0" on a CI
  runner, in a build whose only change was a README (it failed twice in about sixty macOS
  runs). `allocations` now runs each measurement nine times and keeps the smallest figure:
  deterministic code costs the same every time, and a stray thread can only add. Measured
  with an allocating background thread (one allocation per millisecond, like the harness):
  the single-run version failed 37 of 40 runs, the minimum-of-nine version 0 of 40. The helper
  has a deterministic check (noise supplied by a counter, not by timing), called from inside
  the one test.
- **I broke this rule within the hour.** Adding a second `#[test]` to the file (a `size_of`
  ceiling) made two threads run at once and the figures jumped (`div().add_class` read 4
  instead of 2). Fold every new check into the single test, or use another file.
- **Guard.** `the_hot_paths_stay_within_their_allocation_budgets`

### L16. Report the regression you caused

The first P4 attempt (escaping clean runs with `push_str`) made the dense-escape benchmark
2.6× slower, because the entity table was passed as a `fn(u8) -> …` **pointer**, which is not
inlined into the hot loop. Passing it as a generic `impl Fn` fixed the builds but not the
dense case, whose per-run cost (two `push_str` plus a char-boundary check) is inherent without
`unsafe`. The PR states both numbers: prose-like text 21.8 → 10.3 µs, adversarial text
19.7 → 55.6 µs. A win on realistic input and a loss on adversarial input is a trade-off to put
in front of the owner, not to hide. Details: [`performance.md`](performance.md).

- **Guard.** `performance.md`, `benches/render.rs`

### L22. Chase the finding the baseline hands you

The first baseline showed `html!` at ~1.8× the builder, against a project rule that it is
"only sugar". The cause was three intermediate copies (`to_string()`, an owned `String` key
for a literal, a rebuilt content string), not the macro's structure. Fixing them cut the build
by 40% and the allocations from 5 to 3 with an identical tree. When a measurement contradicts
a stated rule, the discrepancy is usually the cheapest win in the file.
Safe-by-construction trick used: a `fmt::Write` adaptor that escapes each piece it receives,
valid because escaping is per character (escaping the pieces equals escaping the whole).

- **Guard.** `a_display_value_is_escaped_as_it_is_formatted`,
  `several_text_children_are_joined_into_one_content_string`

### L23. A decision that was right in the issue can be wrong after a later fix

Issue #35 proposed skipping the pretty writer's `DropIfEmpty` rollback for `Element` children,
"because an element is never empty". That was true when written. Batch A's S2 fix then made an
element with an invalid tag render **nothing**, so the rollback is now what prevents a blank
line. Applying the issue as written would have reintroduced the bug. Before implementing an
old issue, re-read it against what has changed since; the premises are the part that rot.
Close it with the evidence, not with a half-applied change.

- **Guard.** `an_unsafe_tag_name_renders_nothing`

### L24. "Analysed, not applied" is a result

Of the six remaining performance issues, one was a clear win (`html!`), one a small one
(`trusted_url`, 4 → 3 allocations), and four were measured or reasoned and **not** applied:
`Box<Element>` (+1 allocation per element child for ~72 B saved per text node), a larger
initial stack (−3%, inside the noise, +5 KB per tiny render), caching attribute validity
(moves the cost, does not remove it for build-once/render-once), and an O(depth) stack (no
benchmark shows the cost). Each got a comment on its issue with the number, and a ceiling test
where one was cheap (`size_of`). A guard that notices regression is the deliverable when the
optimisation is not.

- **Guard.** `the_hot_paths_stay_within_their_allocation_budgets`

---

## Batch D — Security hardening

### L25. A guard that has to know where it is: pass the context

(S7, #25, PR #66)

`data:image/svg+xml` is inert as an `<img src>` and runs script as an `<iframe src>`. A URL
policy that sees only the attribute name and value cannot tell them apart, so it is wrong in
one direction whatever you choose: block it everywhere and legitimate inline SVG images break;
allow it everywhere and frames run script. `is_blocked_in(tag, key, value)` takes the element,
and the writer passes `element.tag()` (the same trick as the raw-text ancestor counter, L3).
`is_blocked(key, value)` stays as the context-free form. Other items in the same PR: `srcset`
must be checked per candidate, because normalising the whole value deletes the spaces that
separate candidates (since 2.0.2 the value is decoded first and split at its commas after,
L48); `srcdoc` is markup, not a URL, so its replacement is empty, not `#`.

Say what you did **not** do. `<meta http-equiv=refresh content="0;url=javascript:…">` is left
alone because the HTML specification tells browsers to ignore a `javascript:` URL there, and
checking it needs the element's other attributes. That reasoning is in `SECURITY.md`.

- **Guard.** `data_documents_are_blocked_where_they_run_and_allowed_where_they_do_not`,
  `srcdoc_is_blocked_unless_it_is_opted_into`, `srcset_is_checked_one_candidate_at_a_time`

### L26. Pick the escaper for the language the text will be read in

(S8, #26, PR #67)

JSON inside `<script>` is read by the HTML parser first and by a JSON parser second.
HTML-escaping (`&lt;`) is wrong: JSON does not decode entities, so the data changes. Raw is
wrong: `</script>` ends the element. The right escaper writes `<`, `>`, `&` and U+2028/2029 as
JSON `\uXXXX` escapes, which the HTML parser does not see and the JSON parser reads back as
the same characters. That is a fourth escaper, `escape_json_script`, deliberately separate from
the three HTML/XML ones (AGENTS.md rule 3). It does not validate the JSON (no dependency); it
makes valid JSON safe to embed. Untrusted text inside script *code* has no safe form, and the
docs say so.

- **Guard.** `json_ld_cannot_be_broken_out_of_by_a_value`,
  `json_ld_keeps_the_document_and_only_rewrites_what_is_dangerous`

### L27. Reject what the format cannot represent, not only what is dangerous

(S9, #27, PR #65)

One control character in a feed title is not an XSS, but it makes the XML ill-formed and a
reader rejects every entry. `escape_xml` drops the characters XML 1.0 cannot hold (listed in
its docs; boundaries tested on both sides, including U+FFFD and U+10000 which are legal).
Links in a sitemap or feed must be absolute `http(s)`, because readers render them as
something to click. And a **test written from a reference can encode a bug**: a ported test expected
`isPermaLink="true"` for `urn:uuid:1234`; the RSS 2.0 specification makes `true` a promise
that readers may open the guid, so the Rust test now expects `false`, says so in its comment,
and the change is in `CHANGELOG.md`. Check the specification before copying a ported
assertion.

- **Guard.** `xml_drops_exactly_the_characters_xml_1_0_cannot_hold`,
  `a_link_that_is_not_http_is_left_out_of_the_feed`, `an_explicit_guid_wins_over_the_link`

### L28. An opt-in counter in the hot loop: monomorphise it away

(S10, #28, PR #64)

`with_max_depth` needs a count of open elements. Incrementing and decrementing it for every
element cost **+6–7%** on the 10,000-item benchmark, and moving the test around inside the
`match` did not help; the cost was the counter itself. Making the writer generic over a
`const LIMITED: bool` compiles two copies: the unlimited one has no counter at all. Result:
within noise. Measure, then try the structural fix, and keep the benchmark number in the PR.
The same change turned `indent` into a private field filtered in `with_indent` (spaces and
tabs, at most 16): a pub `String` that is written at the start of every line is an injection
point (L11), and `renderWithIndent(untrusted)` from JavaScript was one.

- **Guard.** `an_indent_that_is_not_whitespace_is_dropped`,
  `a_depth_limit_gives_the_same_bytes_streamed_and_whole`,
  `a_depth_limit_drops_what_is_deeper_in_both_modes`

### L29. Supply chain: resolve pins from the source, and say what you could not run

(S11, #29, PR #68)

34 action references were pinned to commit SHAs, each resolved with
`gh api repos/<owner>/<repo>/commits/<tag> --jq .sha` and written with the version in a
comment. Two actions select behaviour by **branch name** (`dtolnay/rust-toolchain@stable`,
`taiki-e/install-action@cargo-deny`); once pinned by SHA the name is gone, so the choice moves
into `with: toolchain:` / `with: tool:`. Other changes: `permissions: contents: read`,
`persist-credentials: false`, job timeouts, the release refuses a tag off `main` or without a
green CI run, and `id-token: write` only where it is used.

A workflow cannot be run locally. Say which changes were only syntax-checked (`release.yml`,
`docs.yml`) and which have a real test (`ci.yml`, once CI runs on it). And remember that CI
only triggers for the branches it names: **stacked PRs whose base is not `main`/`develop` get
no CI**, so the one that changes the workflow must be checked after the chain lands. Do not
guess a permission scope you cannot confirm (`configure-pages` kept `pages: write`).

- **Guard.** `.github/workflows/ci.yml`, `.github/workflows/release.yml`,
  `scripts/check-knowledge-base.sh`

---

### L40. A fluent builder promises that call order is document order

(`src/core/node.rs`, #110)

The site built a contact line as `p().child(strong().text("Owner: ")).text(NAME)` and the page
showed `NAME` first. `Element` kept text in a `content` slot that the renderer always wrote
before the children, so the position of `.text()` in the chain meant nothing, and a second
`.text()` silently replaced the first. No test noticed: the assertions counted lines and
looked for substrings, and only a screenshot showed it.

- **Rule.** In a builder, anything that appends keeps the order of the calls. Text added after
  a child is a child; text added before any child may stay in the cheap leaf slot.
- **Rule.** Assert order on the rendered string (`<p><i>Owner: </i>Ada</p>`), not with
  `contains` and not by counting.
- **Guard.** `child_then_text_keeps_call_order`, `text_then_child_then_text_keeps_call_order`,
  `two_text_calls_append`

---

### L41. A destructive call must know the directory is its own, not only that it is not catastrophic

(`src/ssg.rs`, #115)

`clean()` refused `/`, `..`, the home directory, the working directory and its ancestors. It
still emptied `./dist` of whatever directory the process ran from: `StaticSiteGenerator::new("dist")`
resolves against the cwd, so a build started from another project (`cargo run --manifest-path`)
deleted that project's output. The guard was a list of catastrophic paths with no notion of
ownership, and the existing test asserted that `dist` was accepted.

- **Rule.** Before `remove_dir_all`, show the directory is yours: missing, empty, or carrying a
  file you wrote (`.molt-output`). Refuse a symbolic link as the root.
- **Rule.** Test ownership with a temporary directory and an absolute path, never by changing
  the working directory (L5); the spelling of the path does not change the answer.
- **Guard.** `clean_refuses_a_directory_it_did_not_make`, `clean_empties_a_directory_that_has_the_marker`,
  `clean_refuses_an_output_directory_that_is_a_symlink`

---

### L42. A changelog entry can vanish in a merge and the build stays green

(`CHANGELOG.md`, #134)

Four entries of the 2.0.0 cycle (#112, #113, #114, #116, plus `ssg::OUTPUT_MARKER`) were gone
from `[Unreleased]` although the code was in. Each PR had added a `### Added` heading under
`[Unreleased]`, and git merged them without a conflict into four headings with the same name.
The conflict resolver then read the section into a dict keyed by heading, so every pass kept
only the last `### Added` and dropped the others; a rebuilt branch that took a whole file from
an older branch (`git checkout <old> -- CHANGELOG.md`) did the same by hand. Nothing failed,
because nothing compared the changelog with the code.

- **Rule.** Do not take a whole file from another branch in a merge; resolve the conflict in
  it. When a script merges sections, treat a repeated heading as a list to extend, never as a
  key to overwrite.
- **Rule.** Ask the code, not the history: every `pub` item added since the last tag has to be
  named in `[Unreleased]` (or in the version section a release branch moves it to) (`scripts/check-changelog.sh`, step 8 of `verify.sh`, run in CI with
  the tags fetched).
- **Guard.** `scripts/check-changelog.sh`

---

### L43. A workflow that runs only on `main` has to be reproduced before the merge

(`scripts/verify.sh`, 2.0.0)

`docs.yml` builds the rustdoc for GitHub Pages with `RUSTDOCFLAGS="-D warnings"` and runs only on
a push to `main`. The doc comment of `Debug for Element` (#79) linked with brackets to a private
constant, which `-D warnings` turns into an error, and nothing on a pull request ran that build:
the release was merged and tagged, the crate published, and only then did Pages fail.

- **Rule.** Whatever a workflow that is not part of a pull request's checks does, put the same
  command in `verify.sh`, so it fails on the branch.
- **Rule.** Do not link with brackets to a private item from a public doc comment; write it as
  plain code.
- **Guard.** `scripts/verify.sh`

---

### L46. A rule that depends on the ancestor is asked of every node kind, every spelling and every way an element ends

(`src/core/node.rs`, `src/core/tags.rs`, the review of 2.0.1)

L3 escaped `<` and `>` in attribute values under a raw-text ancestor. A review of 2.0.1 found
four other ways out of the same elements; each ran script in Chromium 159. A `Node::comment`
child: raw text has no comments, so a `</noscript>` in one ended the element. `textarea` and
`title`, which the parser also reads as text. `Element::new("NOSCRIPT")`: the list was matched
by case and a browser ignores it. And `iframe().self_closing(true)`, which left the element
open. L3's list came from the bug report, and its fix from the one node kind in it.

- **Rule.** When the writer learns a context, go through every node kind (text, raw, comment,
  fragment, element) and every way an element is opened and closed, and decide each there.
- **Rule.** Take the set from the specification of whoever reads the output (the tokenizer's
  RAWTEXT, RCDATA, script data and PLAINTEXT states) and match names as it does.
- **Rule.** State it as a property, with a model of the reader written apart from the crate
  (L36): the one below fails with any one of the four fixes switched off.
- **Guard.** `a_comment_under_a_raw_text_parent_is_not_written`,
  `an_attribute_under_textarea_or_title_cannot_end_the_element`,
  `a_raw_text_tag_is_recognised_in_any_case`,
  `a_self_closing_raw_text_element_is_still_closed`,
  `no_escaped_string_becomes_a_tag_wherever_it_is_put`,
  `csp_hash_is_of_the_bytes_a_raw_text_parent_gets`

### L47. A proof of ownership is written only where the claim is true

(`src/ssg.rs`, the review of 2.0.1)

L41 made `clean()` ask for the `.molt-output` marker. Every write left the marker, whatever
the directory already held, so one `write_file` into a folder of someone else's files made it
Molt's to empty: the proof was issued by the act it was meant to authorise. The same review
found `copy_asset` writing through a link left at its temporary name (`fs::copy` opens its
destination) and `copy_dir` copying into itself a directory that did not exist yet.

- **Rule.** Leave the marker only when everything in the directory will be yours: it was
  missing or empty. Ask, and mark, before creating anything else: the parent directories
  change the answer, and a write that fails half-way must not leave the directory unmarked.
- **Rule.** A second path to the same effect (a copy beside a write) gets the same guard, or
  a comment and a test saying why it differs.
- **Rule.** A fact about the filesystem that the call itself changes is asked again after it.
- **Guard.** `writing_into_a_directory_that_already_had_files_does_not_mark_it`,
  `the_first_write_marks_a_missing_or_an_empty_directory_however_deep_it_lands`,
  `a_first_write_that_fails_still_leaves_the_directory_marked`,
  `only_a_missing_or_an_empty_directory_is_unclaimed`,
  `copy_asset_does_not_write_through_a_link_left_at_its_temporary_name`,
  `copy_asset_does_not_write_into_a_file_left_at_its_temporary_name`,
  `copy_dir_does_not_copy_an_output_directory_it_creates_into_itself`,
  `copy_dir_does_not_copy_its_destination_into_itself`

### L48. Decode, then split; and an allow list matches the whole value

(`src/core/url_policy.rs`, the review of 2.0.1)

Three gaps in one policy, each a comparison made on the wrong form of the value. A `srcset`
was split at `,` and each candidate decoded, but a browser decodes first, so `&#44` was a comma
the policy never saw. The raster list for `data:` URLs in frames matched a prefix, and
`data:image/png+xml` starts with `data:image/png`. The decoder knew `&colon;` but not `&sol;`,
and `data:text/html` has a `/` in it. A fourth was a missing row: an SVG `<animate>` with
`attributeName="href"` writes its `values` into a link's `href`.

- **Rule.** Bring the value to the form the browser acts on (decoded, whitespace dropped) and
  only then split or compare it.
- **Rule.** A list that allows matches the whole value; only a list that blocks may match a
  prefix. An unknown value then fails closed.
- **Rule.** A partial decoder says which references it knows and why those are enough: here,
  every character the comparisons turn on. Add a comparison, revisit the list.
- **Guard.** `a_srcset_is_decoded_before_it_is_split`,
  `an_embedded_data_url_passes_only_as_exactly_a_raster_type`,
  `a_named_slash_cannot_spell_a_data_document`,
  `an_svg_animation_cannot_carry_a_script_url_into_an_href`,
  `a_script_url_is_not_written_as_an_item_of_a_list`,
  `a_frame_is_not_given_a_data_url_it_would_render_as_a_document`

### L49. What a destructive call believes, no other call can be told to write

(`src/ssg.rs`, the audit of the fix in L47)

L47 stopped the writers from leaving the marker in a directory that had files. An audit of
that fix wrote it anyway: `write_file("x", ".molt-output")`, a page whose slug was
`.molt-output`, and `copy_dir` of a directory Molt had built, whose marker went with the
pages. `clean()` then emptied a directory of someone else's files. The fix had guarded the
act of marking and left the marker's name an ordinary path.

- **Rule.** A file one call trusts is a reserved name for every call that takes a path:
  refused as any component, and left behind when a tree is copied.
- **Rule.** Compare the name as the filesystem under the site does, not as `==` does: case
  (APFS, NTFS), the invisible characters HFS+ ignores, what Windows drops from the end of a
  name. Refusing too much costs nothing here.
- **Rule.** Say what form the proof has (a regular file) and accept no other.
- **Rule.** A fixed guard is attacked by someone who did not write the fix, before it ships.
- **Guard.** `no_write_can_be_told_to_make_the_marker`,
  `the_marker_is_recognised_however_a_filesystem_would_fold_its_name`,
  `copy_dir_leaves_the_marker_of_its_source_behind`,
  `a_marker_that_is_not_a_file_does_not_hand_a_directory_over`

### L50. "Not found" is an answer about a path, and the question was about a directory

(`src/ssg.rs`, the security audit before 2.1.0)

L47 lets the first write mark a directory that was missing or empty. An audit spelled the
output directory `project/site/../public`, with `site` absent and `public` holding someone's
files. The system reports such a path as not found, because it cannot walk through `site`;
`is_missing_or_empty` took that for "missing"; `create_dir_all` then made `site`, the path now
named the full `public`, and the marker went into it. Under its plain name `clean()` would
have emptied it.

- **Rule.** An error from the filesystem describes the path you gave, not the thing you meant.
  Before acting on "missing", make the path exist and put the question to the thing itself.
- **Rule.** A guard proven on plain paths is tested with the other spellings of the same
  place, and here that is `..` through a component that is not there. (A symbolic link on the
  way is another, and was tried by hand in the review: a link to a full or an empty directory,
  and a dangling one, left no marker where there were files. No test keeps it.)
- **Rule.** Keep the cheap question for the common case, and repeat it only where the proof is
  about to be written.
- **Guard.** `a_directory_reached_through_a_missing_component_is_not_marked`

## Process lessons

### L17. Chain commands with `&&` when a failure must stop the chain

`cargo clippy …; … ; git commit` committed a change that failed clippy, because `;` ignores the
exit status. It was caught before the push and fixed with `--amend`. Use `&&`, or check each
status, whenever a later step is irreversible (commit, push, publish).

### L18. Stacked PRs: test every tip, expect conflicts in shared prose

Independent branches off `develop` conflicted as soon as two of them edited `node.rs` and
`SECURITY.md`. Stack them (each branch built on the previous, each PR based on the previous
branch), rebase, and run the test suite **at every tip**, not only at the end. Docs that
several PRs extend (`SECURITY.md`, `AGENTS.md`) are the usual conflict site.

### L19. Tool availability is a fact to report, not to work around

`cargo-deny` was not installed on the dev machine, so `./scripts/verify.sh` always showed one
failure. State it ("fails only on the missing `cargo-deny`; CI runs it") and move on. Do not
edit the script to skip the check, and do not install tools globally unasked.

### L20. Clippy (pedantic) rules that bit, and the fix

| lint | where | fix |
| --- | --- | --- |
| `manual_assert_eq` | deep-tree tests | keep `assert!(a == b)`, `#[allow]` with the reason (L6) |
| `needless_pass_by_value` | wasm by-value args | allow with the "consumes the JS handle" comment (L12) |
| `elidable_lifetime_names` | helper fns | drop the named lifetime |
| `items_after_statements` | tests with a helper `fn` | declare the helper first |
| `semicolon_if_nothing_returned` | closures in benches | add the `;` |
| `cast_possible_truncation` | `u64 as usize` | keep sizes as `usize`, widen with `as u64` |
| `expect_used` | benches | `let _ = fallible();` with a comment, or handle the error |
| `needless_borrow` | testing a `&T: Render` impl | go through a generic `fn through<T: Render>(t: T)` |

### L21. An edit that matched nothing looks exactly like an edit that worked

Four tests (S2's and S4's) were "added" by a script doing `text.replace(anchor, anchor +
new_test)`. The anchor existed only on a different branch, so `replace` returned the text
unchanged, raised nothing, and the commit and the PR text claimed tests that did not exist.
Both fixes were merged without coverage; a knowledge-base guard check found it later (#57).

- **Rule.** `str.replace`, `sed -i` and most scripted edits return success when nothing
  matched. Assert the anchor is present (`assert anchor in text`) or use the Edit tool, which
  fails on no match.
- **Rule.** After adding a test, check that the **test count rose** and that the test is
  listed by name in the run (`cargo test <name>`), not just that the suite is green.
- **Rule.** Prove a new test can fail: switch the fix off (a one-line mutation such as
  `if false && …`), see the test fail, restore. This is the only check that catches a test
  that exists but asserts nothing.
- **Rule.** Do not write "covered by `test_x`" in a commit or PR body until `grep -rF "fn
  test_x"` finds it.
- **Guard.** `scripts/check-knowledge-base.sh`, `an_unsafe_tag_name_renders_nothing`,
  `angle_brackets_in_attributes_are_escaped_only_under_raw_text_parents`

### L30. Scripted anchors drift when an earlier change lands in between

While adding the URL policy I matched `BLOCKED_SCHEMES … ;\n\n/// The value written…` and it
did not match, because the previous PR (S9) had inserted a function between those two lines.
It failed loudly **because the script asserted the anchor** (L21), nothing was written, and
the fix was to read the file as it is now. Also: the shell here is zsh, which does not
word-split an unquoted variable, so `set -- $pair` silently produced one argument and the
first batch of `gh api` calls hit URLs like `.../commits/v7@`. When a command "works" but
returns nonsense, check the shell semantics before the data.

- **Guard.** `scripts/check-knowledge-base.sh`

### L31. A prose guide that compiles still has to compile on every target

(#70, #73)

`MIGRATION.md` and `GETTING_STARTED.md` are included in `lib.rs` as doc tests, so a snippet
cannot rot, and that caught a wrong claim of mine on the first run (an attribute value keeps a
literal `<script>`; only the quote is escaped). But the same include broke `develop`:
`wasm-pack test` runs the doc tests for `wasm32`, where `molt::ssg` does not exist even with
the feature on, and two guides use it. I had run `--all-features` and `--no-default-features`
and not that path. **Rule:** a `cfg` on a doc-test module must name every dimension the code
under test depends on (here feature *and* target), and the command CI runs for a target is the
command to run locally. `verify.sh` now runs `wasm-pack test --node` when it is installed.

- **Guard.** `scripts/verify.sh`, `GETTING_STARTED.md`, `MIGRATION.md`

### L32. Backticks inside a double-quoted shell argument are executed

(#73)

`gh pr create --body "… the `develop` branch …"` ran `develop` as a command ("command not
found") and published a body with the word missing. Markdown is full of backticks. Write the
body to a file with a quoted heredoc (`<<'EOF'`) and pass `--body-file`, then read the result
back (`gh pr view --json body`) before moving on. The same applies to commit messages built
with `-m "…"`.

- **Guard.** `scripts/check-knowledge-base.sh`

### L33. Re-verify a claim about someone else's code at the moment you publish it

(#80, `docs/history/upstream-findings.md`)

Nine findings about the original library were written down while porting, and eight were
right. The ninth ("its writes are not atomic") was copied from an earlier note and was
**wrong**: reading the source once more, right before filing, showed `atomically: true` and a
temporary file plus a move. The temporary-file collision I had paired with it was a bug in
the Rust port itself (`with_extension` replaces the extension). Filing it would have put a
false accusation in another project's tracker, and a false claim had also been sitting in
`docs/history/PORTING.md`. **Rule:** a statement about code you do not own is checked against
that code on the day it is published, with the file and line in the report; and a claim that
is withdrawn is withdrawn in the record too, with the reason.

A second rule from the same task: read the target's own policy before choosing the channel.
That project's `SECURITY.md` asked for private disclosure, so the six injection-class findings
went in as **draft security advisories** (visible to maintainers only, publishable later) and
only the three robustness findings as public issues. A public disclosure cannot be undone; a
draft can be published in one click.

- **Guard.** `docs/history/upstream-findings.md`

### L34. Calibrate the experiment before trusting its verdict

(the allocation test, #82)

To prove the flaky test fixed, I first injected background noise that allocated every 30 µs.
The "fixed" test failed 30 of 30 runs, which seemed to refute the fix. It refuted the
experiment: the tests run in a debug build, where one window is tens of microseconds, so every
window of every repetition was hit, and no minimum could escape. The noise was far heavier than
the thing it imitated. With noise at the harness's real rate the numbers were 37 of 40 before
and 0 of 40 after. **Rule:** when an experiment contradicts your fix, ask whether the
experiment resembles the failure (rate, duration, build profile) before concluding either way,
and report both runs. Keep the reproduction out of the repository unless it is deterministic.

- **Guard.** `tests/allocations.rs`

### L35. A second `trap ... EXIT` replaces the first

(`scripts/verify.sh`)

`verify.sh` creates a temporary log near the top and, further down, a temporary crate for the
smoke test. Each registered its own `trap '...' EXIT`; the second **replaced** the first, so the
log file was never removed, and the smoke log had been left on a fixed `/tmp` path that the
earlier "use `mktemp`" change had missed. Register one trap that removes everything
(`trap 'rm -f "$LOG"; rm -rf "$SMOKE_DIR"' EXIT`), and count the files in the temp directory
before and after a run to see that nothing is left behind (it was `0` and `0`). A security fix
that leaves the same pattern one screen further down is half a fix: after changing a pattern,
`grep` for its other uses.

- **Guard.** `scripts/verify.sh`

### L36. State the invariant, run it on hostile input, and let a surviving mutation tell you what it does not say

(`tests/invariants.rs`)

The libFuzzer targets need nightly and a separate job, so on most runs nothing hammered the
escapers. `tests/invariants.rs` states the same properties (an escaped string contains no
markup and unescapes back to the input; a comment never closes early; a tag name renders as
itself or not at all; no spelling of `javascript:` survives in a URL attribute as a browser
reads it; the XML generators emit well-formed text; no path writes outside the output
directory) and checks them on tens of thousands of inputs from a fixed-seed PRNG, in every
`cargo test`. Three things came out of writing it:

- **It found a real gap.** `is_http_url` trimmed leading whitespace "like a browser", so a
  feed link of `"\thttps://…"` was accepted and written with the tab. An allow list should be
  stricter than the deny list it complements. Fixed, with a doctest.
- **Two failures were the test's, not the library's** (newlines in the *data* mistaken for
  blank lines from the writer; a user file named `.index…` mistaken for a leftover temporary).
  Say so, and fix the test; a property that cries wolf gets ignored.
- **Mutation-check every property.** Six deliberate breakages (comment neutraliser, tag
  validation, scheme check, quote escaping, `..` in paths, the trim) were each caught by the
  right test, except one: removing the explicit `..` refusal **survived**, because the second
  loop in `resolve` drops `..` components anyway. The property said "nothing escapes", the
  contract says "a path with `..` is refused". The test now asserts the contract too, and that
  mutation is killed.

- **Guard.** `escape_text_neutralises_markup_and_round_trips`,
  `a_comment_never_closes_early`, `no_generated_path_lands_outside_the_output_directory`

### L37. Test the crate you publish, not the checkout you built it from

(`Cargo.toml` `exclude`)

`cargo package` verifies that the tarball *compiles*. It does not run the tests, and the tests
may read files the tarball does not contain. Extract the `.crate` into an empty directory and
run `cargo test --all-features` there (480 passed). The same inspection showed the tarball
carried `rust-toolchain.toml`, which makes rustup install extra components and a wasm target
for anyone who builds inside it (an offline packager fails), plus `AGENTS.md` pointing at a
`.claude/` directory that is not shipped. List what ships with `cargo package --list` and ask,
for each file, who needs it. Do this before a first release, when nobody has complained yet.

- **Guard.** `Cargo.toml`

### L38. A CI matrix leg can run a different compiler than its name says

(`.github/workflows/ci.yml`)

For the whole life of the repository the CI had a `Test (…, 1.85)` leg, green, backing the
`rust-version = "1.85"` in `Cargo.toml` and the badge in the README. Every one of its 19 `rustc`
invocations was `.rustup/toolchains/stable-…`. The repository's `rust-toolchain.toml` says
`channel = "stable"`, and rustup lets that file override the default toolchain that the setup
action installs. It was found only because a *new* job asking for nightly failed with "`#![feature]`
may not be used on the stable release channel". Running the suite on 1.85.1 locally showed the
claim was true all along; the CI simply had never tested it.

- **Rule.** A job named after a toolchain must prove it is using that toolchain. Set
  `RUSTUP_TOOLCHAIN` (it outranks the file) and add a step that fails when `rustc --version`
  is not what the leg asks for.
- **Rule.** A green check proves only what it ran. When a check backs a public promise (MSRV,
  platform support, a feature flag), read its log once and confirm the thing it claims.
- **Rule.** A new job that fails is information, not noise: this one was the only reason the
  gap was found.
- **And the real compiler found more.** Once the 1.85 leg ran 1.85, it failed under the CI's
  `-D warnings` on a lint the newer compiler does not raise there (`unused_allocation`), in a
  test of mine, `Box::new(el).render()`. Reproduce a CI failure with the CI's own flags
  (`RUSTFLAGS="-D warnings"`), not the bare command: I had already run the suite on 1.85.1
  without them and it passed. The lint was right in a way that mattered: calling `.render()`
  on a `Box<Element>` auto-derefs to the element's method, so that test never exercised
  `impl Render for Box<T>`. Going through a generic `fn through<T: Render>(t: T)` does.

- **Guard.** `.github/workflows/ci.yml`

### L39. An unquoted `$(…)` expands the globs it prints

`check-knowledge-base.sh` read each rule's `paths:` globs with `for glob in $(awk …)`. The
shell word-split the output and then **pathname-expanded** every word: `.claude/**` became the
directories under `.claude/` (bash 3.2 treats `**` as `*`), three of which were not yet
tracked, so the check failed on paths that were never in the file. With tracked paths the bug
is worse because it is invisible: `src/**/*.rs` expands to real files, and a glob that matches
nothing would be reported as fine.

- **Rule.** Never iterate an unquoted `$(…)` whose lines may contain `*`, `?` or `[`. Read
  line by line (`while IFS= read -r line; do …; done < <(…)`), or `set -f` around the loop.
- **Rule.** A guard that passes on the committed tree can still be wrong. Run it once with an
  input that must fail (a glob that matches nothing, a file the map does not list) and see
  the failure before trusting the green.
- **Guard.** `scripts/check-knowledge-base.sh`

### L44. A tool's default can come from where the tool was built, not from where it runs

(#156, `scripts/fuzz.sh`)

The nightly Fuzz workflow failed on every scheduled run from the day it reached `main`, for two
months, and no target ever built. `cargo fuzz` passes `--target` to cargo, and its default is
the platform **cargo-fuzz itself** was compiled for. Its only Linux release binary is musl,
which is what the install action falls back to, and the sanitizers cannot link a static libc.
The error asked for a `std` of a target nobody had named, on a host that was gnu all along.

- **Rule.** With a prebuilt build tool, name the target (`--target`, read from `rustc -vV`)
  instead of taking the tool's default.
- **Rule.** A workflow only a schedule runs gets one `workflow_dispatch` run on its branch
  before the merge, and its first scheduled run is read. L43 is the same rule for a workflow
  that runs only on `main`; this one was outside the gate on purpose, so nothing made it loud.
  Fuzz now also runs, for a few seconds a target, on a pull request that touches `fuzz/`,
  `scripts/fuzz.sh` or the workflow itself, so a change to it is tried before it merges.
- **Rule.** Reproduce a CI-only build failure before pushing a guess: a `cargo-fuzz` built for
  musl in a gnu container failed the same way on another architecture, and passed with the fix.
- **Guard.** `scripts/fuzz.sh`, `.github/workflows/fuzz.yml`

### L45. A branch the configuration names is never deleted, and `origin/<branch>` is not the remote

(`.github/dependabot.yml`, `.claude/rules/git-workflow.md`)

`gh pr create --base develop` answered "Base ref must be a branch". `develop` had been deleted
on GitHub six seconds after #155 (`develop` into `main`) merged, with the *Delete branch* button
that every merged pull request shows. For two months nothing could be opened against it, and
Dependabot, whose `target-branch` is `develop`, has no run after 2026-10-24. The session had
branched from `origin/develop` all the same: a plain `git fetch` keeps the tracking ref of a
branch that is gone, so the name resolved to a commit two months old.

- **Rule.** `main` and `develop` are never deleted. After a `develop` into `main` merge, leave
  the button alone; if `develop` is gone, recreate it from `main` before anything else.
- **Rule.** Before branching from a remote branch or naming it as a base, ask the remote:
  `git fetch --prune origin`, or `git ls-remote --heads origin <branch>`. A tracking ref is a
  local cache.
- **Rule.** A branch named in `dependabot.yml` or under a workflow's `branches:` is a
  dependency on that branch existing. When a tool that opens pull requests goes quiet, check
  that its target is still there.
- **Guard.** `.claude/rules/git-workflow.md`, `.github/dependabot.yml`,
  `.github/workflows/ci.yml`

### L51. `cargo package` leaves its own copy where cargo looks for the library

(`scripts/verify.sh`, `.claude/commands/release.md`)

A test added to `tests/performance.rs` did not compile: "no `audit_document` in
`accessibility`", for a function that was in `src/accessibility.rs` and passed its unit tests.
`cargo build` called the library `Fresh`. The release of 2.0.2 had ended, four days earlier,
with `cargo publish --dry-run`, which builds the packaged copy under `target/package/` into
the same target directory. Cargo gives that build the identity of the checkout's own, so its
record of what the library was built from named `target/package/molt-framework-2.0.2/src`,
files nobody edits. Every test that links the default-feature library (the integration tests,
the golden ones, the doc tests) ran the packaged code, and passed.

- **Rule.** Package into a target directory of its own: `cargo publish --dry-run --target-dir
  <dir>`, `cargo package --target-dir <dir>`. Run that way, the checkout's cache is untouched.
- **Rule.** A test result is about the binary that ran. When an error contradicts the source
  in front of you, ask what was compiled (`cargo build -v` says `Fresh`, or `Dirty` and why)
  before doubting the code.
- **Rule.** A green suite proves nothing about an edit the build did not see. `verify.sh`
  looks for the packaged copy in the build records before it builds, and rebuilds the package
  from `src/` when it finds it.
- **Guard.** `scripts/verify.sh`, `.claude/commands/release.md`

### L52. A rule that only prose states is already broken

(`scripts/check-knowledge-base.sh`, `.claude/rules/docs.md`)

`AGENTS.md` and the docs rule both said that nothing in the code refers to `docs/history/`.
Four files did: the module docs of `molt::wasm` and `molt::core::escape`, the docs of
`SeoBuilder` and the benchmark, each sending the reader to a section of the original
specification. The directory is excluded from the package, so on docs.rs three of those
pointers led to a file the reader does not have. Nobody broke the rule afterwards: the commit
that moved the documents there rewrote the four pointers to the new path, and the sentence
that said "nothing refers to it" was written without being asked of the tree.

- **Rule.** A sentence of the form "nothing in X does Y" is a search. Write the search into a
  script that `verify.sh` runs, in the same change as the sentence.
- **Rule.** A comment that explains a choice by pointing at a document says the reason in its
  own words too. The pointer can rot or be left out of the package; the reason cannot.
- **Rule.** Make the search as wide as the sentence, and say what it cannot see. The first
  version looked for the directory's path; a review found it blind to the documents' own
  names and to another case, and found two comments that said only "the spec", which no
  search finds and a reader did.
- **Rule.** A check that greps for a string keeps that string out of itself (here each name
  is put together from halves), or it finds its own source and fails for ever.
- **Guard.** `scripts/check-knowledge-base.sh`

# Tasks — define-plugin-download

## 1. The loader

- [x] 1.1 `crates/daemon/src/plugin.rs`: add `pub struct Download` with public `channel`, `command`,
  `image`, `pre_download` and `post_download` fields (the last two `Option<String>`, `image`
  `Option<PathBuf>`), give `Plugin` the field and `Plugin::download(&self) -> Option<&Download>`,
  and validate the block in `load_document` after `check_channels`: absent is fine; present and not
  an object - including an explicit `null`, which the field's shape must keep distinct from absence
  rather than letting an `Option`-shaped field swallow it - fails `config-invalid` naming the
  document; the object decodes into a private
  `DownloadFile` whose errors become the same failure; `channel` must be `serial:0`..`serial:3` or
  an alias exactly one of this document's `channels` entries declares; `command` must be non-empty
  and its first element neither empty nor all ASCII whitespace, with every `{`/`}` pair naming exactly
  `port`, `baud_rate` or `image`; `image` must be non-empty, not all ASCII whitespace and relative,
  and is resolved against the document's directory without reading it; both hooks must match
  `[A-Za-z_][A-Za-z0-9_]*`. Unknown members inside the block are ignored, and every failure goes
  through `invalid(document, ...)`. Extend the module doc's list of members, reword its "the only
  file that later travels to a board" sentence to name the package's contents, and reword the
  sibling-import failure's "the script is the only file that travels to a board" clause the same
  way.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test -p hand-daemon plugin'`
  exits 0 with the existing plugin tests still green, and
  `rg -n 'pub struct Download|pub fn download' crates/daemon/src/plugin.rs` shows both items.

  OUTPUT: exit 0 - `rg -n 'pub struct Download|pub fn download' crates/daemon/src/plugin.rs` answers
  `:56 pub struct Download {` and `:274 pub fn download(&self) -> Option<&Download>`; the suite
  reports `54 passed; 0 failed; 277 filtered out` (40 pre-existing cases still green). The loader
  gained `Present(Option<Value>)` (an explicit `null` stays present), `DownloadFile`, and
  `check_download` after `check_channels`; the module doc's member list names the block and its
  "only file that later travels" sentence, like the sibling-import failure, now says a package
  carries the manifest and the script.

- [x] 1.2 `crates/daemon/src/plugin.rs` tests: one case per rule - a document without the block
  reports none; a valid block with all five members reports them, the image resolved; a minimum
  block with only `channel` and `command` reports the two and no image or hooks; `download` as a
  string and `download` as `null` each fail naming the document; an unknown member inside the block
  validates; a repeated
  member inside the block fails naming it; a canonical channel validates without a `channels`
  entry; an alias this document declares validates and names its channel; an undeclared alias, an
  alias two entries declare, an empty `command`, an absent `command`, an ASCII-whitespace
  `command[0]`, `{baud}`, `{Image}`, `{port`, `port}`, an absolute `image`, an empty `image`, an
  ASCII-whitespace `image`, `2prepare` and `pre download` each fail `config-invalid` naming the
  document; `["prog", ""]` validates; and a hook the script does not define validates.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test -p hand-daemon plugin'`
  exits 0 and names every new case.

  OUTPUT: exit 0 - `54 passed; 0 failed; 277 filtered out` with 14 new `plugin_download_*` cases:
  absent, full block, minimum block, canonical channel, declared alias, undeclared-or-repeated
  alias, non-object (`string`, `null`, array, number), unknown member, repeated member, empty
  command, empty later argument, placeholders, image, hooks (shape and unresolved name).

- [x] 1.3 `crates/daemon/src/plugin.rs`: two review findings on the block's judgement. (a) An entry
  whose `alias` is `""` SHALL NOT count as declaring an alias, so `download.channel` `""` fails
  `config-invalid` naming the document - the channel loader refuses that alias, so it names no port
  any bench can use. (b) A `DownloadFile` decode failure SHALL name the document with a position,
  like the document decode does, rather than only serde's type error: re-read the document text with
  a private shape whose `download` member is typed, report that message through `invalid`, and fall
  back to the first error if that re-read unexpectedly succeeds. Add unit cases: `download.channel`
  `""` with an entry declaring alias `""`; `download.command` as a string; `download` missing
  `command`.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test -p hand-daemon plugin'`
  exits 0 with the three new cases named and every earlier case green.

  OUTPUT: exit 0 - `57 passed; 0 failed; 277 filtered out` (54 before) with the three new cases
  named: `plugin_download_rejects_an_empty_channel` (task 1.4 replaced its rule with the usable-alias
  one, so the case now lives on as `plugin_download_rejects_a_name_that_is_not_a_usable_alias`),
  `plugin_download_rejects_a_command_that_is_not_an_array`,
  `plugin_download_rejects_a_block_missing_a_command`. (a) The alias arm's empty-name test landed in
  `check_download_channel`, and 1.4 widened it to the loader's three conditions. (b) A decode
  failure re-reads the text through
  a private `PositionedDownload { download: DownloadFile }` and reports serde's positioned message
  through `invalid`, falling back to the first error if the re-read unexpectedly succeeds; the two
  decode cases assert both serde's words and `line`, so an unpositioned message cannot pass.
  `rustfmt --check` on the file exits 0.

- [x] 1.4 `crates/daemon/src/plugin.rs`: judge the alias arm by the channel loader's own rule, not
  only by "some entry declares it". After the canonical check, an otherwise-eligible name SHALL be
  non-empty, contain no ASCII whitespace and not match the reserved `serial:<digits>` shape
  (`hand_contracts::is_reserved_channel_name`); a name that fails SHALL be refused
  `config-invalid` naming the document and the name, with a message saying it is not a usable alias
  rather than that no entry declares it. Add unit cases: `download.channel` `" "` and `serial:7`,
  each with an entry declaring exactly that alias. Replace the current empty-channel case's
  expectation with this rule.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test -p hand-daemon plugin'`
  exits 0 with the new cases named and every earlier case green.

  OUTPUT: exit 0 - `57 passed; 0 failed; 277 filtered out` with
  `plugin_download_rejects_a_name_that_is_not_a_usable_alias` running `""`, `" "` and `serial:7`,
  each with a `channels` entry declaring exactly that alias, and asserting every failure says "not a
  usable channel alias", names the channel and (through the helper) the document. After the
  canonical check, `check_download_channel` refuses an empty name, one containing ASCII whitespace,
  and one matching `hand_contracts::is_reserved_channel_name` (so `serial:4` and `serial:07` too),
  before the declared-alias count; the two earlier refusals are unchanged. `rustfmt --check` exits 0.

- [x] 1.5 `crates/daemon/src/plugin.rs` and `doc/design.md:113` (task 1.4's rule, two prose places
  that still omit it): `Download::channel`'s rustdoc and the design paragraph's `channel` sentence
  SHALL both say the alias must be one the channel loader accepts - non-empty, without ASCII
  whitespace, not a reserved `serial:<digits>` spelling.

  Verify: `rg -n -A6 'The channel the programmer talks over' crates/daemon/src/plugin.rs` and
  `sed -n 113p doc/design.md | rg -o 'channel.*one of'` both show the clause, and
  `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test -p hand-daemon plugin'` exits 0
  with 57 passed.

  OUTPUT: exit 0 - `57 passed; 0 failed; 277 filtered out`, `rustfmt --check` on the file clean. The
  rustdoc now reads "The channel the programmer talks over: `serial:0`..`serial:3`, or one alias
  exactly one entry of the document's `channels` declares that the channel loader accepts -
  non-empty, without ASCII whitespace and not a reserved `serial:<digits>` spelling - because a name
  no bench can resolve is refused at load", and `doc/design.md:113`'s member list carries the same
  clause while keeping the qualified `hand call` sentence verbatim.

## 2. The command's inheritance

- [x] 2.1 `crates/hand/tests/plugin_check.rs`: a document carrying a valid `download` block reports
  the same members as the same document without the block in both modes - only
  `package.total_bytes` and the sections' `offset`/`length` differ, because the manifest is that
  document's own bytes - and the block itself appears in neither mode; a document whose block is not
  an object, whose `channel` is unknown, whose `command` is empty and whose `image` is absolute each
  exit non-zero as `config-invalid` with empty stdout in both modes. Leave the existing cases
  untouched.

  Verify: `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test --test plugin_check'`
  exits 0 and names the new cases.

  OUTPUT: exit 0 - `7 passed; 0 failed`, the five existing cases untouched (`git diff --numstat` =
  `182 0`). `a_download_block_changes_no_reported_member` compares both modes with and without the
  block: equal after dropping `document` and `package`'s `total_bytes`/offsets, no `download` key,
  none of the block's values printed. `a_broken_download_block_fails_both_modes` runs a non-object
  block, an unknown channel, an empty command and an absolute image in both modes: exit 1, empty
  stdout, `config-invalid` naming the document.

- [x] 2.3 `doc/design.md:113`: qualify the sentence that names the consumers of a broken block - a
  `hand call` refuses it only when that document's script is present, because a call answers "no
  local script" from an absent script before any document rule is judged and then takes the board's
  copy. Keep the rest of the paragraph as it is.

  Verify: `rg -n 'hand call' doc/design.md` shows the qualified sentence at `:113` and no other
  claim that a call refuses a document whose script is absent.

  OUTPUT: exit 0 - `rg -n 'hand call' doc/design.md` answers `:97` (the discovery projection),
  `:113` and `:116`; `:113` now reads "a `hand call` refuses a broken block as `config-invalid`
  instead of ignoring an unknown member - only while that local document's script is present,
  because an absent script answers the call's fallback to the board's copy before the block is
  read". `:116` already states that only an absent file, document or script falls back, and `:97`
  makes no claim about refusal. `git diff --numstat` on `doc/design.md` is `1 1`.

- [x] 2.2 `doc/design.md:113`: add the `download` block to the paragraph that lists the document's
  members - optional, an object, `channel` (`serial:0`..`serial:3` or an alias this document's
  `channels` declare, one entry only), `command` (argv, `{port}`/`{baud_rate}`/`{image}` only),
  `image` (relative, resolved, never read at load), `pre_download`/`post_download` (identifiers,
  unresolved here) - say that a broken block is `config-invalid` for `plugin check`, `device setup`
  and a `hand call` that loads the document, while the channel loader keeps its own degradation, and
  reword the paragraph's
  "that one file is what later travels to a board" to name the package's contents. Leave line 114
  (`plugin check`'s reported members) unchanged.

  Verify: `rg -n 'download' doc/design.md` shows the member list and no claim that `plugin check`
  reports the block.

  OUTPUT: exit 0 - `rg -n 'download' doc/design.md` answers `:22` (the method namespace) and
  `:113` (the member list). `:113` now carries the block's five members, the document-local alias
  rule, ASCII whitespace and the closed-brace placeholder rule, the unread image, the identifier
  hooks, and the three consumers that refuse a broken block (`plugin check`, `device setup`, a
  `hand call`), with the channel loader's degradation unchanged. `git diff --numstat` is `1 1`;
  `:114` is untouched.

## 3. Evidence

- [x] 3.1 Record one `hand plugin check` run on scratch documents: a valid block with all five
  members (`--json` and the default text), and one broken block per failure family (object, alias,
  command, placeholder, image, hook) showing `config-invalid`, empty stdout and a non-zero exit.
  Keep `/tmp/team/define-plugin-download/transcript.log` and the per-command files under
  `/tmp/team/define-plugin-download/out/`, and read the document from a scratch directory, not from
  the repository fixture.

  Verify: `test $(grep -c '^\$ ' /tmp/team/define-plugin-download/transcript.log) -eq $(grep -c '^exit ' /tmp/team/define-plugin-download/transcript.log)`
  and every recorded exit matches the expected one.

  OUTPUT: exit 0 - `/tmp/team/define-plugin-download/transcript.log` holds 9 `$ command` / 9
  `exit` lines: `valid-json=0` and `valid-text=0` on one scratch document with all five members
  (image `../fw/app.bin` never created; the JSON has no `download` key), and `object=1`,
  `object-null=1`, `alias=1`, `command=1`, `placeholder=1`, `image=1`, `hook=1`, each with empty
  stdout and a `config-invalid` naming its own document (e.g. "the `download` member must be one
  JSON object in .../object/plugin.json", "the download command's `{baud}` is not one of port,
  baud_rate and image"). `test $(grep -c '^\$ ' transcript.log) -eq $(grep -c '^exit ' transcript.log)`
  exits 0.

- [x] 3.2 The whole chain, run once in the verify stage: `cargo fmt --check` unwrapped, then
  `bwrap --dev-bind / / --tmpfs /sys/class/tty sh -c 'cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo doc --workspace --no-deps --document-private-items'`,
  then `openspec validate --all --strict`.

  Verify: each command exits 0 (the hardware-free namespace keeps the pre-existing
  `device_setup::no_port_reports_the_board_and_the_published_path` failure out of the run);
  OUTPUT: exit 0, logs under `/tmp/team/define-plugin-download-verify/`. `cargo fmt --check` clean;
  the namespaced chain green - every suite `0 failed` (hand lib 36, `plugin_check` 7, daemon lib
  334, `serve_device` 78), clippy and rustdoc with no warning, the pre-existing
  `device_setup::no_port_reports_the_board_and_the_published_path` kept out by the namespace;
  `openspec validate --all --strict` `8 passed, 0 failed`. The narrow re-runs reproduce (plugin 57
  passed, `plugin_check` 7 passed) and the nine recorded 3.1 commands re-run byte-identically. the workspace run names `plugin_check`, `plugin` and the daemon's
  `plugin` module tests; rustdoc and clippy print no warning; `openspec validate --all --strict`
  reports every change valid.

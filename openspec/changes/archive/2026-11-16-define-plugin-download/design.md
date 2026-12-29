# Design — define-plugin-download

## D1. The block is read by the one loader, and typed as a struct

The validation lives in `Plugin::load_document`, after `check_channels`, so every consumer that
reads a product document inherits it: `Plugin::load` (which `hand plugin check` and `device setup`
call), `load_if_script_present` (which a call uses) and `local_script`. Nothing is validated in a
CLI command, so `hand plugin check` cannot drift from `device setup`.

`Document` keeps `#[serde(default)] download: Present`, where `Present(Option<Value>)` is a private
newtype: `Deserialize` reads one `Value` into `Some`, and `Default` is `None`, which the field's
`#[serde(default)]` uses only when the member is absent. The newtype exists because every
`Option`-shaped field swallows an explicit `null` before its inner type is read - `Option<Value>`,
`Option<Option<Value>>` and `Option<Present>` all answer `None` for `null` - so a `download` that is
present and `null` would silently read as absent. Here it becomes `Present(Some(Value::Null))` and
reaches the same "not an object" refusal as a string or a number, while the member being absent is
the only `None`. That value is then decoded into a private `DownloadFile` with the five
members, and an error from that decode becomes `config-invalid` naming the document: a missing
`channel`, a non-string `command` element, a number where a hook belongs. Unknown members inside the block are ignored because `DownloadFile`
does not `deny_unknown_fields` - the document's rule is that an unimplemented member validates.

A repeated member name inside the block is already refused before this runs: `Envelope` builds the
strict value tree for the whole document, so the duplicate is reported against the document, and no
second check is written here.

## D2. Public shape: `Download` with public fields, `image` resolved

```rust
pub struct Download {
    pub channel: String,
    pub command: Vec<String>,
    pub image: Option<PathBuf>,
    pub pre_download: Option<String>,
    pub post_download: Option<String>,
}
```

`image` is stored resolved against the document's directory in the loader, exactly as `script` is:
one resolution point, and a caller that opens the image does not have to know where the document
was. `Plugin::download(&self) -> Option<&Download>` answers the block. Public fields, not getters,
because the struct carries declared settings rather than an invariant to protect - `ChannelEntryFile`
and `LocalScript` are the same shape in this module.

`Plugin` gains one field, `download: Option<Download>`, so `Debug`/`Clone` keep working and the
loader is the only constructor.

## D3. `channel`: canonical first, then this document's own aliases

`CanonicalChannel::parse` decides the canonical case, so `serial:0`..`serial:3` are accepted even
when the document declares no entry for them - the block names the port a programmer uses, not a
configured baud rate, and a product may legitimately point at a channel it leaves at built-in
defaults.

Otherwise the name is an alias, and only this document's `channels` array decides it: zero entries
declaring it, or more than one, is `config-invalid`. The name must also be an alias the channel
loader would accept - non-empty, no ASCII whitespace, not a reserved `serial:<digits>` spelling -
because `Plugin::load` does not judge entry aliases and a document that only `plugin check` reads
would otherwise accept a name no bench can resolve. The DUT file is deliberately not consulted: a
plugin document must mean the same thing in every bench that references it, and a bench that
renames a channel would otherwise change which port the product's programmer command uses. This is
also why the duplicate-alias rule is judged here and only when the block names an alias - documents
without `download` keep today's behaviour exactly.

The check runs after `check_channels`, so a document whose entries are already wrong is reported
there first, in the same order both commands see today.

## D4. `command`: an argv template, not a shell line

`command` is a non-empty array of strings, used verbatim as argv: no shell, no splitting, no
quoting rules. Only `command[0]` is screened (empty or all ASCII whitespace fails) because an empty
argument is legitimate later in the array. Placeholders are recognised textually: every `{` must
close with `}` and the text between must be exactly `port`, `baud_rate` or `image`; a stray `}` is
the same failure as an unterminated `{`, and `{{` is two stray braces rather than an escape. There
is no substitution here - this change only says what a valid template is.

The alternative - validating with a general template engine, or allowing arbitrary `{...}` - was
rejected: a later downloader must be able to render every valid template with three values, so an
unknown placeholder can only be an authoring mistake, and failing it in `plugin check` is earlier
and cheaper than failing it on a bench.

## D5. `image`: resolved, never stat

When declared, the path must be non-empty (not all ASCII whitespace) and relative, and it is joined to
the document's directory without normalisation or canonicalisation; `..` and a path that leaves the
directory are legal, as they are for `script`. The loader does **not** check that the file exists:
the firmware it names is often not built yet, and `hand download <IMAGE>` may name a different file
at run time - a `plugin check` that failed on a missing artifact would refuse the document exactly
when an author is still writing it. A later download command reports a missing image as its own
failure, when it is about to use it.

Nothing about the image reaches the package builder: `build_with_layout` reads the document and the
script, so an image is never a section and the canonical fixture package is unchanged.

## D6. Hooks: shape only

`pre_download` and `post_download`, when present, must match `[A-Za-z_][A-Za-z0-9_]*`. Python
keywords are accepted (`in`, `for` are valid shapes but absurd names), matching the existing
convention that a function name is screened by shape and the board reports what it cannot run. The
loader stores the names; it does not resolve them in the script, because a document whose hooks do
not exist is a download-time failure, not a document failure, and the same rule keeps the document
carrying no board state.

## D7. Failure text

Every rejection goes through the module's existing `invalid(document, detail)`, so the message ends
`in <document>` like every other document failure, and `DiscoveryError::config_invalid` keeps the
one error kind the CLI already maps. Messages name the member and what was wrong:
`the download block names `x`, which is neither serial:0 through serial:3 nor an alias this document's channels declare`,
`the download command is empty`, `the download command's `{baud}` is not one of port, baud_rate and image`,
`the download image `/tmp/app.bin` must be a path relative to the document`, and
so on. No new kind, no new member in any answer, no hint field.

## D8. The spec moves one sentence

`product-plugin` currently says `script` is "the one file that travels to a board", and the same
claim is repeated in `plugin.rs`'s module doc, in its sibling-import failure, and in
`doc/design.md:113`. Once an image is named by the document, that sentence is false in the letter
even though it stays true for scripts, so the requirement is renamed to "The script is one script
file that travels" (a `RENAMED` block plus the modified body), the block's requirement says an image
is not a package section, and the three prose sentences are reworded to name the package's
contents. Everything else is additive: five requirements (the optional object; the channel; the
command and its placeholders; the image; the hooks), each with one behaviour and its own scenarios.

## D9. What does not move

No CLI flag, no command, no daemon method, no IPC contract, no `ErrorKind`, no firmware, no
`hand-fw`, no package format, no fixture. The one behaviour that does move is a refusal every
document consumer inherits: a `hand call` whose local document carries a broken block - and whose
script is present, since an absent script answers the fallback before the block is read - now fails
`config-invalid` instead of ignoring an unknown member, exactly as any other document rule it
shares. `hand plugin check`'s reported members and text are
unchanged - a valid `download` block does not appear in its output, because the command reports the
package and a download block has no package effect. `device setup` fails on a broken block because
it already loads the document before it writes anything.

## D10. Evidence without a board

The block is a host-side JSON contract, so evidence is unit tests in `plugin.rs` (one per rule, a
full block, the minimum block), integration tests in `crates/hand/tests/plugin_check.rs` (a valid
block leaves both output modes reporting the same members as the same document without it - only
`package.total_bytes` and the section offsets differ, because the manifest is that document's own
bytes; each broken shape fails `config-invalid` with empty stdout), and one recorded `hand plugin
check` run on a scratch document. `cargo test -p hand-daemon plugin` and `cargo test --test plugin_check` are the impl and
review commands; the full workspace, `clippy`, `doc`, `fmt` and `openspec validate --all --strict`
run once, in the verify stage.

## Risks

- **Two readers of the block.** A later `hand download` may re-read `plugin.json` itself rather than
  `Plugin::download()`. Mitigation: the type is public and the loader is the only validator; the
  download change's brief will say it reads this accessor.
- **Alias resolution is document-local.** A bench that renames a channel makes `download.channel`'s
  alias name a different port than the one the product meant. Accepted deliberately (D3): the
  document must mean the same thing everywhere, and a bench-level override of a product's programmer
  port is not a feature this change grants. The alias arm is judged by the channel loader's own
  rule, so an empty name, one with ASCII whitespace and a reserved `serial:<digits>` spelling are
  refused rather than accepted as names no bench can resolve.
- **No image existence check.** A typo in `image` surfaces only when a download runs, which is later
  than a `plugin check` could have caught it. Accepted (D5) because the artifact legitimately may not
  exist at document-authoring time.
- **Requirements count.** Six requirements for five settings is more than the alignment's "3 ADDED"
  sketch; each was split so no requirement mixes two behaviours and none exceeds the ~500-character
  body that `--strict` reviews comfortably.

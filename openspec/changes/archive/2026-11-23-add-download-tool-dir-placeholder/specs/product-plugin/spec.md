# Spec Delta

## MODIFIED Requirements

### Requirement: Plugin references resolve against the document

Schema path members a plugin document declares, such as `script` and `image`, SHALL
resolve relative to the directory holding `plugin.json`, never relative to the working
directory or to the DUT file that references the plugin. A `script` MAY resolve outside
that directory, so products may share one script: living elsewhere SHALL NOT be refused,
and a reader MAY report it. Embedded command elements SHALL instead follow this
capability's executable-resolution and argv-template rules.

#### Scenario: Resolution ignores the working directory

- **WHEN** a command runs from an unrelated directory and loads a plugin whose `script` is `actions.py`
- **THEN** the sibling `actions.py` is found and the document validates

#### Scenario: A shared script outside the plugin directory

- **WHEN** `plugin.json` declares `script` `../shared/actions.py`, which exists and reads as text
- **THEN** the document validates and that file is the script the package carries

#### Scenario: A resource argument is not a document reference

- **WHEN** the selected command carries `{tool_dir}/targets/chip.yaml` and the document is outside the selected tool's directory
- **THEN** the argument uses the selected tool-directory value, without being rebased to the document or DUT directory

### Requirement: The download command is an argv template

A target's `command` SHALL be required and SHALL be a non-empty array of strings used
as an argv template. Its first element SHALL be neither empty nor all ASCII whitespace;
a later element MAY be empty. Each element MAY carry `{port}`, `{baud_rate}` and `{image}`,
repeated or in any element. `{tool_dir}` MAY occur, repeated or mixed with those values,
only in the second and later elements. An unpaired `{` or `}`, an unknown placeholder,
or `{tool_dir}` in the first element SHALL fail as `config-invalid` naming the document
and target; a placeholder refusal SHALL also name that placeholder. At download execution
the rendered first element SHALL follow the executable-resolution rules; later rendered
elements SHALL remain verbatim arguments.

#### Scenario: A valid command template

- **WHEN** `command` is `["esptool.py", "--port", "{port}", "write_flash", "0x0", "{image}"]`
- **THEN** the document validates and the command is carried verbatim

#### Scenario: The command is empty

- **WHEN** `command` is `[]`, absent, or its first element is `""` or all ASCII whitespace
- **THEN** the document fails as `config-invalid` naming the document

#### Scenario: An element after the first is empty

- **WHEN** `command` is `["prog", ""]`
- **THEN** the document validates, because an empty argument is legitimate

#### Scenario: An unknown placeholder

- **WHEN** an element carries `{baud}` or `{Image}`
- **THEN** the document fails as `config-invalid`, naming the document and the placeholder

#### Scenario: Braces do not pair

- **WHEN** an element carries `{port` or `port}`
- **THEN** the document fails as `config-invalid` naming the document

#### Scenario: Validation does not need an installed tool

- **WHEN** `hand plugin check` validates a structurally valid document naming `probe-rs` on a host with no such tool
- **THEN** the check succeeds without resolving or starting the tool

#### Scenario: A resource placeholder is allowed in an argument

- **WHEN** `command` is `["probe-rs", "run", "--chip-description-path", "{tool_dir}/targets/chip.yaml", "{image}"]`
- **THEN** the document validates and retains each element as declared

#### Scenario: A resource placeholder cannot choose its own executable

- **WHEN** the first command element contains `{tool_dir}`, by itself or within other text
- **THEN** loading or checking the document fails as `config-invalid`, naming the document, target and `{tool_dir}`, without resolving or starting a tool

#### Scenario: Placeholder names remain case-sensitive

- **WHEN** an argument contains `{Tool_dir}` or `{toolDir}`
- **THEN** the document fails through the unknown-placeholder `config-invalid` path

#### Scenario: A valid resource template needs no installed resource

- **WHEN** `hand plugin check` checks a valid `{tool_dir}` argument with neither the tool nor the named resource installed
- **THEN** it succeeds without looking up the executable or checking the resource

### Requirement: A download holds one lease across its hooks and its programmer

The command SHALL lend one channel with holder `download` and the selected `hw_id`,
render `{port}` from the lease's port and `{baud_rate}` and `{image}` from the settled
values, and derive `{tool_dir}` from the selected executable when referenced. It SHALL
render the executable, resolve it once and render later arguments by this capability's
rules, using every later argument verbatim with no shell and no splitting. It SHALL call
`pre_download` before tool resolution and the child, and `post_download` after the child,
in that order. A hook SHALL run on the board the lease named, its output SHALL be
discarded, and its failure SHALL stop the download before the child or end it after.

#### Scenario: The whole sequence runs in order

- **WHEN** the selected target declares both hooks and the programmer exits `0`
- **THEN** the daemon receives `channel.lend`, `device.run` for the pre-hook, then the child runs, then `device.run` for the post-hook, then `channel.release`

#### Scenario: A failed pre-hook stops the child

- **WHEN** `device.run` for the pre-hook fails
- **THEN** the programmer does not run and that failure's kind is reported

#### Scenario: A failed child skips the post-hook

- **WHEN** the programmer exits non-zero
- **THEN** no post-hook call is made

#### Scenario: Tool resolution fails inside the lease

- **WHEN** the lease was acquired, the pre-hook succeeded or was skipped, and the executable cannot be resolved
- **THEN** no programmer or post-hook runs, `config-invalid` is reported, and the lease is released exactly once; a release failure does not replace the resolution failure

#### Scenario: The pre-hook precedes discovery even with a resource placeholder

- **WHEN** the command uses `{tool_dir}`, bundled discovery would fail, and the declared pre-hook itself fails
- **THEN** the hook's failure wins, tool discovery and the child are not reached, no post-hook runs and the lease is released exactly once

#### Scenario: Directory derivation fails inside the lease

- **WHEN** the pre-hook succeeded or was skipped, an argument references `{tool_dir}`, and the selected candidate has no non-empty parent path
- **THEN** `config-invalid` is reported, no child or post-hook runs, the lease is released exactly once, and a release failure does not replace that failure

#### Scenario: A selected resource-using tool cannot start

- **WHEN** the selected executable cannot start and its command references `{tool_dir}`
- **THEN** startup reports `config-invalid` with the requested program, selected path and reason, tries no alternative, skips the post-hook and releases the lease exactly once

## ADDED Requirements

### Requirement: The tool directory belongs to the selected executable candidate

`{tool_dir}` SHALL be the native parent path of the exact executable candidate passed
to process creation. It SHALL retain that candidate's source-specific absolute or
relative base. Derivation SHALL NOT canonicalize the selected tool again, follow its
link target for a different directory, rebase to the document or alter lookup priority.

#### Scenario: The bundled winner also supplies the resources

- **WHEN** one bundled `tools/<package>/probe-rs` candidate wins over a PATH tool
- **THEN** `{tool_dir}` is the bundled candidate's parent under the resolved Hand installation, not the PATH tool's directory

#### Scenario: The first PATH match supplies an absolute directory

- **WHEN** no bundled candidate matches and the first usable PATH entry supplies the executable
- **THEN** `{tool_dir}` is the absolute parent of that selected PATH candidate, including when the entry was explicitly relative or empty

#### Scenario: An explicit path retains its execution base

- **WHEN** the executable is explicitly `./custom/prog`, or `C:tools\probe-rs` on Windows
- **THEN** `{tool_dir}` is respectively `./custom`, or `C:tools`, without making it absolute or rebasing it to the document

#### Scenario: A candidate link is an entry rather than a new resource root

- **WHEN** a selected candidate path is a symbolic link to an executable in another directory
- **THEN** `{tool_dir}` names the parent of the candidate path, not the parent of the link target

#### Scenario: Absolute does not mean a second canonicalization

- **WHEN** the selected PATH candidate includes `..`, or a bundled package directory is a link
- **THEN** directory derivation retains the selected candidate's native parent path instead of resolving it to another spelling

### Requirement: Tool-directory derivation is demanded only by its placeholder

A command without an original `{tool_dir}` argument SHALL NOT gain a tool-directory
validation step. When an original argument references it and the selected candidate
has no parent or an empty parent path, the command SHALL fail as `config-invalid`
naming the requested program, selected candidate and `{tool_dir}`; it SHALL NOT panic,
substitute an empty value or silently use the working directory.

#### Scenario: A directory-less candidate is not repaired

- **WHEN** the explicit candidate is `.` or a native root path and an argument references `{tool_dir}`
- **THEN** a missing or empty parent produces the specified `config-invalid` failure inside the lease

#### Scenario: Existing startup failures are not replaced by a directory check

- **WHEN** the same explicit candidate has no usable parent but the original command has no `{tool_dir}` argument
- **THEN** it reaches the existing explicit-path startup behavior without a new parent-directory validation

#### Scenario: A Windows drive prefix is a non-empty parent

- **WHEN** the selected explicit path is `C:probe-rs.exe` on Windows
- **THEN** its `{tool_dir}` value is `C:`; Hand neither rejects it as empty nor substitutes `C:.` or an absolute drive directory

### Requirement: Tool-directory substitution preserves surrounding literal text

An argument SHALL substitute each placeholder within its original template and retain
all other text literally. `{tool_dir}` SHALL NOT cause path joining, separator rewriting,
option parsing, tilde or environment expansion, resource searching or containment checks.
Windows, Linux and macOS SHALL apply the same substitution rule using their native
selected directory values.

#### Scenario: A separator in the template stays literal

- **WHEN** the directory value is `C:\Hand\tools\probe` and the argument is `{tool_dir}/targets/x.yaml`
- **THEN** Windows passes `C:\Hand\tools\probe/targets/x.yaml` as one argument, not a separator-normalized path

#### Scenario: A native verbatim prefix stays literal

- **WHEN** the selected Windows directory value starts with `\\?\` and the template suffix contains `/targets/x.yaml`
- **THEN** Hand preserves both that prefix and the suffix's forward slashes; it does not promise that every tool accepts that spelling

#### Scenario: Option prefixes and repeated values are ordinary text

- **WHEN** an argument is `--config={tool_dir}/a.yaml;backup={tool_dir}/b.yaml`
- **THEN** both placeholders are substituted within that single argument without interpreting the option, semicolon or paths

#### Scenario: Explicit-drive-relative suffixes are not path-joined

- **WHEN** `{tool_dir}` is `C:` and its template is `{tool_dir}/targets/x.yaml` on Windows
- **THEN** the argument is literally `C:/targets/x.yaml`; Hand does not repair it into a drive-relative resource path

#### Scenario: An argument may leave the directory

- **WHEN** an argument is `{tool_dir}/../shared/chip.yaml`
- **THEN** `..` remains literal and Hand imposes no containment restriction

### Requirement: Download templates render once around one executable selection

After the pre-hook succeeds or is skipped, execution SHALL render the first element
with `{port}`, `{baud_rate}` and `{image}`, resolve that result once, then render later
elements with those values and `{tool_dir}` when referenced. Each element SHALL be
scanned exactly once during execution-time rendering. Inserted values SHALL never be
rescanned or revalidated as templates, and spawning SHALL use the same selected candidate.

#### Scenario: A value containing placeholder text is not a new template

- **WHEN** the selected image path contains literal `{tool_dir}` and an argument contains `{image}`
- **THEN** the substituted image text keeps its literal braces without injecting a tool directory into that value

#### Scenario: A tool directory contains braces

- **WHEN** the selected tool directory contains literal `{image}` or `{tool_dir}`
- **THEN** those characters reach the argument unchanged, without recursive substitution

#### Scenario: The executable may still depend on the original values

- **WHEN** a valid first element uses `{port}`, `{baud_rate}` or `{image}`
- **THEN** those values are substituted once before executable resolution, and literal placeholder-looking text introduced by a value is not refused by a second validation

#### Scenario: Selection and spawning cannot choose different resources

- **WHEN** lookup chooses one executable for a command containing `{tool_dir}`
- **THEN** directory rendering and spawning both use that selection, without a second bundled or PATH lookup

### Requirement: Tool-directory injection retains native path encoding

Injected `{tool_dir}` values SHALL preserve native path bytes or code units when passed
as arguments, including paths not representable as Unicode text. Surrounding UTF-8
JSON template text SHALL remain unchanged. Lossy conversion SHALL be limited to human
diagnostics, not tool-directory argv construction. Existing `{port}`, `{baud_rate}`,
`{image}` and success-report encodings SHALL remain unchanged.

#### Scenario: Native directory units survive injection

- **WHEN** a bundled installation or PATH directory contains a native non-Unicode name and an argument references `{tool_dir}`
- **THEN** the selected executable can receive the exact directory units within that argument, without replacement characters or a UTF-8 conversion failure

#### Scenario: Text and native path data remain one value

- **WHEN** `--config={tool_dir}/targets/chip.yaml` surrounds a non-Unicode directory value with ordinary JSON text
- **THEN** the child receives exactly one native argument with the literal prefix and suffix and the original directory units

### Requirement: Resource availability is the selected tool's responsibility

Hand SHALL NOT precheck a resource referenced through `{tool_dir}` or install, package
or inject one. The selected tool SHALL receive the rendered arguments and decide whether
its resource and path spelling are usable. Resource failures SHALL follow the existing
programmer exit/status and cleanup contracts. This feature SHALL add no HPKG section,
error kind or success-report member and SHALL NOT change inherited PATH or working directory.

#### Scenario: A missing resource is a tool failure rather than a precheck

- **WHEN** the tool starts, receives a nonexistent resource path and exits non-zero for that reason
- **THEN** Hand reports `device-provision-failed` with the existing output tails, skips the post-hook, starts no alternative tool and releases the lease exactly once; a release failure does not replace the tool failure

#### Scenario: A resource-capable installation serves the argument

- **WHEN** the selected bundled, PATH or explicitly named tool receives an accepted resource-path spelling for a file beside that candidate
- **THEN** that tool can read its own installation's resource, not a same-named file beside a losing candidate or in the document directory

#### Scenario: Resource use leaves reporting and environment unchanged

- **WHEN** a command using `{tool_dir}` succeeds in text or JSON mode
- **THEN** the existing eleven-member report and child I/O contracts apply, and the tool inherits the caller's PATH and working directory unchanged

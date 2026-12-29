# Spec Delta

## MODIFIED Requirements

### Requirement: The download command is an argv template

A target's `command` SHALL be required and SHALL be a non-empty array of strings used
as an argv template. Its first element SHALL be neither empty nor all ASCII whitespace;
a later element MAY be empty. Each element MAY carry `{port}`, `{baud_rate}` and `{image}`,
repeated or in any element. An unpaired `{` or `}`, or a placeholder naming anything else,
SHALL fail as `config-invalid` naming the document. At download execution the rendered
first element SHALL follow the executable-resolution rules; later rendered elements
SHALL remain verbatim arguments.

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

### Requirement: A download holds one lease across its hooks and its programmer

The command SHALL lend one channel with holder `download` and the selected `hw_id`,
render `{port}` from the lease's port and `{baud_rate}` and `{image}` from the settled
values, resolve the rendered executable by this capability's rules, and use every later
argument verbatim with no shell and no splitting. It SHALL call `pre_download` before
tool resolution and the child, and `post_download` after the child, in that order. A hook
SHALL run on the board the lease named, its output SHALL be discarded, and its failure
SHALL stop the download before the child or end it after.

#### Scenario: The whole sequence runs in order

- **WHEN** the selected target declares both hooks and the programmer exits `0`
- **THEN** the daemon receives `channel.lend`, `device.run` for the pre-hook, then the
  child runs, then `device.run` for the post-hook, then `channel.release`

#### Scenario: A failed pre-hook stops the child

- **WHEN** `device.run` for the pre-hook fails
- **THEN** the programmer does not run and that failure's kind is reported

#### Scenario: A failed child skips the post-hook

- **WHEN** the programmer exits non-zero
- **THEN** no post-hook call is made

#### Scenario: Tool resolution fails inside the lease

- **WHEN** the lease was acquired, the pre-hook succeeded or was skipped, and the executable cannot be resolved
- **THEN** no programmer or post-hook runs, `config-invalid` is reported, and the lease is released exactly once; a release failure does not replace the resolution failure

### Requirement: A programmer that fails is reported with its status

A child that cannot be started SHALL fail as `config-invalid` naming the requested
program, the selected path when one was resolved, and the startup reason. A child that
exits non-zero, or on Unix dies of a signal, SHALL fail as `device-provision-failed`
naming its status and including the kept last 2000 bytes of each non-empty stream,
and no post-hook SHALL run. Neither a startup failure nor a child failure SHALL
retry another tool candidate.

#### Scenario: A failing programmer is reported

- **WHEN** the programmer exits `1` after writing an error message
- **THEN** the command fails as `device-provision-failed` carrying the status and that
  message's tail

#### Scenario: A programmer that cannot start is a local fault

- **WHEN** the argv's program does not exist
- **THEN** the command fails as `config-invalid` naming the program and releases the
  lease

#### Scenario: A programmer is ended by the platform on Windows

- **WHEN** a programmer is ended by the platform on Windows, which reports an exit
  code and no signal
- **THEN** the command fails as `device-provision-failed` naming that code, without
  claiming a signal death

#### Scenario: A broken bundled tool is not replaced by a PATH tool

- **WHEN** a unique bundled tool is selected but cannot start, and a working tool of the same name exists in PATH
- **THEN** the command reports `config-invalid` naming the command, bundled path and reason, hints at repairing the installation or using an explicit path, never starts the PATH tool, and releases the lease exactly once

#### Scenario: A failed bundled run is not retried

- **WHEN** the selected bundled programmer exits non-zero and another version exists in PATH
- **THEN** the original `device-provision-failed` is reported, the PATH tool and post-hook do not run, and the lease is released exactly once

## ADDED Requirements

### Requirement: Download executable paths bypass name lookup

A rendered executable that is absolute, contains a native directory separator, or has a native path prefix SHALL bypass bundled and PATH name lookup. Explicit relative paths SHALL retain their working-directory-relative execution behavior. The command SHALL neither expand `~` or environment variables nor rebase executable paths to the product document.

#### Scenario: An absolute path overrides a bundled tool

- **WHEN** the command names an absolute executable path and a bundled tool has the same filename
- **THEN** only the explicitly named executable is started with the declared arguments

#### Scenario: A relative path keeps its old base

- **WHEN** the command names `./custom/probe-rs` or a native equivalent and the product document is elsewhere
- **THEN** the executable is taken relative to the working directory, not from the document, bundle or PATH

#### Scenario: A missing explicit path does not fall back

- **WHEN** an explicitly named executable path is absent but a same-name bundled or PATH tool exists
- **THEN** the command fails as `config-invalid` and starts neither alternative

### Requirement: Bare download commands prefer the paired installation

For a rendered executable that is a bare filename, `hand download` SHALL search `tools/<package>/<filename>` beside the resolved running Hand executable before searching PATH. Only direct package directories and files directly within them SHALL participate. Package-directory names SHALL NOT affect priority. Lookup SHALL NOT consult another Hand installation, the home directory, the product directory or arbitrary descendants.

#### Scenario: An installed tool needs no PATH setup

- **WHEN** the installation contains exactly one matching native probe-rs binary under a direct package directory and PATH contains none
- **THEN** a target command beginning with `probe-rs` starts that bundled binary

#### Scenario: The bundle wins over PATH

- **WHEN** one bundled tool and a PATH tool match the same bare command
- **THEN** only the bundled tool runs

#### Scenario: The running installation decides

- **WHEN** two Hand installations have different tools and the command runs from the second installation, even with HOME pointing to the first
- **THEN** only the second installation's bundle participates

#### Scenario: Package renaming and working-directory changes do not matter

- **WHEN** a single package directory is renamed, or the same installed Hand is run from another directory
- **THEN** the same bare command still locates its bundled tool without a product configuration change

#### Scenario: Tool resources are not executable candidates

- **WHEN** a matching filename exists only below a package's `targets` directory or is a directory rather than a regular file
- **THEN** it is not selected as a bundled executable

### Requirement: Bare commands support native executable filenames

Bundled and PATH lookup SHALL support native executable filenames on Windows and Linux. On Windows an extensionless bare name SHALL locate its `.exe` filename, and a name already carrying an extension SHALL be used without adding a second extension. On Linux the bare filename SHALL be used as written. No shell, file association or implicit interpreter SHALL be introduced.

#### Scenario: Windows does not require an exe suffix

- **WHEN** the installed file is `probe-rs.exe` and the command begins with `probe-rs`
- **THEN** Windows starts that file without a user-supplied suffix

#### Scenario: A Windows suffix is not repeated

- **WHEN** the command begins with `probe-rs.exe` and that bundled file exists
- **THEN** Windows selects `probe-rs.exe`, not `probe-rs.exe.exe`

#### Scenario: Linux offers the same bare-command capability

- **WHEN** the native Linux installation contains the executable file `probe-rs`
- **THEN** the same command beginning with `probe-rs` selects that binary

### Requirement: Bundled ambiguity and discovery errors fail closed

Several matching bundled regular files SHALL fail as `config-invalid`, naming the command and candidate paths in stable order, without selecting a version or falling back to PATH. An absent tools directory or no match SHALL permit PATH lookup. A discovery failure other than absence SHALL fail as `config-invalid`, naming the affected path and reason rather than pretending the bundle is empty.

#### Scenario: Duplicate packages are not ordered into a winner

- **WHEN** two direct package directories contain a matching binary and PATH also has a match
- **THEN** the command lists both bundled candidate paths, hints at removing the ambiguity or using an explicit path, runs no programmer and releases the lease exactly once

#### Scenario: An absent bundle is compatible with PATH tools

- **WHEN** the running Hand has no sibling tools directory and PATH contains the requested programmer
- **THEN** the PATH programmer runs

#### Scenario: Broken discovery does not choose a different version

- **WHEN** bundle discovery cannot inspect the tools location because of an I/O failure or an invalid directory layout
- **THEN** `config-invalid` names that location and reason, no PATH tool runs, and the lease is released exactly once

### Requirement: PATH fallback does not add implicit search locations

When no bundled file matches, the command SHALL search the caller's PATH entries in order and start a selected executable by an absolute path. It SHALL NOT add implicit working-directory, Hand-directory or system-directory searches. Relative or empty PATH entries SHALL retain their native explicitly configured meaning. An unset PATH SHALL supply no fallback entries.

#### Scenario: An independently installed tool remains usable

- **WHEN** no bundled tool matches and two PATH directories contain usable native executables of that name
- **THEN** the first PATH match runs with the rendered arguments

#### Scenario: A local same-name file is not implicitly used

- **WHEN** no bundled or PATH tool matches but the working directory or Hand executable directory holds a same-name tool and neither directory is configured in PATH
- **THEN** the command reports a missing tool rather than starting that file, on Windows as well as Linux

#### Scenario: A configured local PATH entry is an opt-in

- **WHEN** no bundle matches and PATH explicitly includes the working directory or a relative directory holding the executable
- **THEN** that PATH entry participates at its configured position

### Requirement: Missing tool diagnostics offer recovery

A missing bare command SHALL fail as `config-invalid`, naming the requested command and paired tools search location, explaining that neither bundled tools nor PATH provided it, and hinting at repairing the Hand tools installation, installing the tool in PATH, or supplying an explicit path. The failure SHALL print no stdout payload and SHALL retain the lease-release contract.

#### Scenario: Nothing provides the requested tool

- **WHEN** the command names `probe-rs` and no bundled or PATH file matches
- **THEN** the error identifies `probe-rs` and the tools search location, provides the recovery hint, stdout stays empty, and the lease is released exactly once

### Requirement: Executable resolution leaves the environment and report unchanged

Tool lookup SHALL NOT mutate the parent environment, persistent PATH, or the programmer's inherited PATH and working directory. It SHALL add no flags, error kinds or success-report members, and SHALL preserve the existing hook, argument, I/O and cleanup contracts. Automatic resource-argument injection, tool installation/version management, terminal aliases and other Hand callers are outside this capability.

#### Scenario: Arguments remain independent values

- **WHEN** a bundled programmer receives rendered arguments containing spaces, non-ASCII text, empty strings or shell metacharacters
- **THEN** every argument after the executable arrives unchanged and separately, without shell interpretation

#### Scenario: Lookup does not alter a tool's environment

- **WHEN** the caller supplies PATH and a working directory and a bundled tool runs
- **THEN** the programmer inherits those values unchanged

#### Scenario: Existing output contracts survive lookup

- **WHEN** a bundled programmer succeeds in text or JSON mode
- **THEN** the same eleven-member report and existing streaming/capture rules apply, with no added executable-path member or lookup-progress output

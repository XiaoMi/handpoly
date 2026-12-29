# Delta — product-plugin

## ADDED Requirements

### Requirement: A target's success evidence is judged in the tail of the stream it names

A target MAY declare `success`, an object that carries at least one of `stdout` and `stderr`, each
a non-empty, non-blank string. An absent `success` SHALL mean the target is not verified and the
exit status remains the only fact that decides its run. A `success` that is present and is not an
object - including an explicit `null` - SHALL fail as `config-invalid` naming the document and the
target; so SHALL an object that names neither stream, one whose member is not a string, and one
whose member is empty or all ASCII whitespace. A member whose UTF-8 byte length exceeds the 1 KiB
tail window the run searches SHALL also fail as `config-invalid` naming the document, the target
and the member, because no run could ever carry it in that window.

A run SHALL count as a success only when the programmer exited `0` **and** every declared stream
carries its text in the last 1 KiB of that stream's captured output. The match SHALL be a literal,
case-sensitive substring of the captured bytes: no pattern, no case folding and no normalization
of line endings. A declared stream that does not carry its text SHALL fail as
`device-provision-failed`, naming the target, the stream, the text sought and the exit status
`0`, and quoting the kept last 2000 bytes of each non-empty stream; no post-hook SHALL run. A
stream that a target does not declare SHALL NOT be consulted, and the two streams SHALL NOT be
interchangeable.

#### Scenario: The evidence is the programmer's last word

- **WHEN** the programmer exits `0` and its stdout ends with the declared `successfully!` inside the last 1 KiB
- **THEN** the download succeeds and reports the same eleven members as an unverified target

#### Scenario: A verdict buried under later output is not credited

- **WHEN** the programmer prints the declared text and then prints more than 1 KiB of further output before exiting `0`
- **THEN** the download fails as `device-provision-failed`, because the rule is what the programmer finished saying

#### Scenario: An exit `0` without the evidence fails

- **WHEN** the programmer exits `0` printing `No uart device connected: g_uart_conn_state = 0` while `stdout` evidence `successfully!` is declared
- **THEN** the download fails as `device-provision-failed` naming the target, `stdout`, the text sought and status `0`, quotes the programmer's output, and runs no post-hook

#### Scenario: A target that declares no evidence is not compared

- **WHEN** a target omits `success` and its programmer exits `0` with arbitrary output
- **THEN** the download succeeds, because nothing was declared to compare

#### Scenario: The two streams are not interchangeable

- **WHEN** only `stdout` is declared and the programmer prints the text on stderr
- **THEN** the download fails as `device-provision-failed`

#### Scenario: A non-zero exit is never rescued by the evidence

- **WHEN** the programmer exits non-zero after printing the declared evidence
- **THEN** the download fails as `device-provision-failed` naming its status, because the evidence rule never masks a real failure

#### Scenario: An empty text is refused rather than credited

- **WHEN** `success.stdout` is `""` or blank
- **THEN** the document fails as `config-invalid` naming the document, the target and `stdout`

#### Scenario: An object that names no stream is refused

- **WHEN** `success` is `{}`
- **THEN** the document fails as `config-invalid` naming the document and the target, because a declaration that demands nothing would verify nothing

#### Scenario: An explicit null is present, not absent

- **WHEN** a target declares `"success": null`
- **THEN** the document fails as `config-invalid` rather than reading the member as absent and silently disabling the rule

#### Scenario: An unimplemented member inside `success` is ignored

- **WHEN** `success` carries a valid `stdout` and an unimplemented member such as `exit_codes`
- **THEN** the document validates and that member has no effect

#### Scenario: The evidence crosses the lease answer

- **WHEN** a lease resolves a target that declares `success`
- **THEN** the lend result carries the evidence beside the target's other members, so the command needs no document of its own

#### Scenario: A lease answer whose evidence cannot be enforced is refused

- **WHEN** the `channel.lend` answer carries `success` with neither `stdout` nor `stderr`, with a member that is empty or all ASCII whitespace, or with a member longer than the 1 KiB tail window
- **THEN** `hand download` fails as `ipc-unavailable` naming the target, runs no hook or programmer, and releases the lease exactly once

#### Scenario: A text longer than the tail window is refused

- **WHEN** `success.stdout` is longer than 1 KiB in UTF-8 bytes
- **THEN** the document fails as `config-invalid` naming the document, the target and `stdout`, because no run could ever carry that text in the last 1 KiB

## MODIFIED Requirements

### Requirement: The download block declares targets

`download` SHALL declare `targets`, a non-empty array of objects. Each element SHALL carry
`name` and `command` and MAY carry `channel`, `image`, `pre_download`, `post_download` and
`success`, each judged by its member's rule. Absent target `channel` SHALL mean no HAND UART.
Every other member of the block SHALL be ignored.

#### Scenario: Two targets validate

- **WHEN** `download.targets` declares `boot` and `app`, each with its own channel and command
- **THEN** the document validates and reports both in declaration order

#### Scenario: A target is complete on its own

- **WHEN** a named target declares `channel` `serial:0` and `command` `["prog"]` while the block declares nothing else
- **THEN** it carries those values, with no member inherited from the block

#### Scenario: An unknown member of the block is ignored

- **WHEN** the block declares valid `targets` and an unimplemented member such as `channel` or `erase`
- **THEN** that member is ignored and does not supply a target's channel

#### Scenario: The block declares no targets

- **WHEN** the block declares no `targets`
- **THEN** it fails as `config-invalid` naming the document and `targets`

#### Scenario: Unknown member inside a target is ignored

- **WHEN** a valid target carries an unimplemented member such as `erase`
- **THEN** that member is ignored and the document validates

#### Scenario: A target's channel follows the rule

- **WHEN** a target declares `channel` `probe` and this document declares no such alias
- **THEN** it fails as `config-invalid` naming the document and `probe`

#### Scenario: A no-UART target is complete

- **WHEN** a target declares `name` and a valid SWD `command` without `channel`
- **THEN** it validates, including as a published manifest, and uses no HAND UART

#### Scenario: A target carries evidence beside its command

- **WHEN** a target declares `name`, `command` and `success`
- **THEN** it validates and reports all three

### Requirement: A programmer that fails is reported with its status

A child that cannot be started SHALL fail as `config-invalid` naming the requested
program, the selected path when one was resolved, and the startup reason. A child that
exits non-zero, or on Unix dies of a signal, SHALL fail as `device-provision-failed`
naming its status and including the kept last 2000 bytes of each non-empty stream,
and no post-hook SHALL run. A child that exits `0` while a declared `success` stream
does not carry its evidence SHALL fail the same way, naming the target, the stream and
the text sought. Neither a startup failure nor a child failure SHALL retry another tool
candidate.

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

#### Scenario: A successful status without its evidence is a failure

- **WHEN** the programmer exits `0` and a declared stream does not carry its text
- **THEN** the command fails as `device-provision-failed` naming the target, the stream, the text and status `0`, quotes each stream's kept tail, and runs no post-hook

#### Scenario: A broken bundled tool is not replaced by a PATH tool

- **WHEN** a unique bundled tool is selected but cannot start, and a working tool of the same name exists in PATH
- **THEN** the command reports `config-invalid` naming the command, bundled path and reason, hints at repairing the installation or using an explicit path, never starts the PATH tool, and releases the lease exactly once

#### Scenario: A failed bundled run is not retried

- **WHEN** the selected bundled programmer exits non-zero and another version exists in PATH
- **THEN** the original `device-provision-failed` is reported, the PATH tool and post-hook do not run, and the lease is released exactly once

# Spec Delta

## MODIFIED Requirements

### Requirement: Full-duplex channel attachments

`hand channel attach <CHANNEL>` SHALL connect stdin to writes and received bytes to stdout, default to `--tail 0`, replay before live bytes, and allow concurrent attachments. Detach SHALL NOT stop capture. Lease acquisition SHALL terminate affected attachments; attach to a reserved or lent channel SHALL fail immediately.

When stdin is a terminal on a Unix host, attach SHALL hold that terminal in raw mode for the whole attachment and restore the terminal it found on every exit path. Attach SHALL offer no option for this: a terminal is always raw. stdin that is not a terminal SHALL never be put into raw mode.

In raw mode the daemon SHALL receive exactly the bytes typed, except for the escape prefix `0x01` (`Ctrl-A`): `Ctrl-A Ctrl-C` ends the attachment as a clean exit with status 0, `Ctrl-A Ctrl-A` sends one literal `0x01`, and `Ctrl-A` followed by any other byte sends that byte with the prefix swallowed. Bytes that the line discipline would otherwise consume — `Ctrl-C` `0x03`, `Ctrl-D` `0x04`, `Ctrl-Z` `0x1a`, `Ctrl-\` `0x1c` — are ordinary data, so typing them sends those bytes.

In raw mode, escape handling SHALL be a two-state machine over the stdin byte stream that spans reads: the byte following a `0x01` decides, and a `0x01` still awaiting its follower is held as state rather than emitted, dropped, or reordered. Bytes before a prefix SHALL be delivered before the byte it resolves to, bytes after it SHALL keep capture order, and a read that yields no byte SHALL send no input. A `Ctrl-C` follower SHALL end the attachment after the bytes already emitted from that read, and any byte after it in the same read SHALL be discarded. A pending prefix SHALL be dropped when input ends without its follower, and SHALL never be sent as a bare `0x01`.

Raw mode SHALL begin after the attach acknowledgement and before replay, so replayed bytes reach an unmangled terminal and bytes typed during replay are already escaped. The terminal SHALL be restored on the ordinary end of the attachment, on `Ctrl-A Ctrl-C`, on a daemon or local failure, on a panic, and on `SIGINT`, `SIGTERM`, `SIGHUP` and `SIGQUIT`, which end the process with status `128 + the signal number`. The signal handlers SHALL be installed when raw mode is entered, before the terminal becomes raw, and SHALL never be installed for stdin that is not a terminal, which keeps the default signal behaviour. A failure to restore the terminal SHALL be reported as `internal` instead of a clean exit; when the attachment already failed, that failure stays the reported cause.

`--record`, `--json` and `--tail` SHALL keep their behaviour in raw mode: replay precedes live bytes, `--record` keeps holding received bytes only and never stdin, each `channel.data` payload is still one JSONL object in JSON mode, and stdin is still raw binary.

#### Scenario: Replay joins live capture

- **WHEN** an attachment requests a nonempty tail while new bytes arrive and no lease is being acquired
- **THEN** each selected replay byte and each subsequent live byte is delivered once, in capture order, without a gap or duplicate at the boundary

#### Scenario: Multiple attachments

- **WHEN** two clients attach to one channel without a lease
- **THEN** both receive captured bytes and either client can write without obtaining exclusive ownership

#### Scenario: Attach while offline

- **WHEN** a known channel is offline and neither reserved nor lent
- **THEN** attach delivers any requested retained tail and remains attached to receive bytes if capture resumes

#### Scenario: Lease closes attachments

- **WHEN** a channel with attachments is being lent
- **THEN** those attachments terminate with `channel-lent`, no new delivery starts after reservation, and already-issued pre-lease data may finish before the terminal error

#### Scenario: Attach while lent

- **WHEN** a known channel is lent or reserved for a pending lease
- **THEN** attach fails immediately as `channel-lent` rather than waiting for release or starting replay

#### Scenario: Client closes

- **WHEN** one attachment's process or connection closes
- **THEN** that attachment detaches, other attachments remain usable, and daemon capture continues unless an owned lease is also being released

#### Scenario: Attachment cannot keep up

- **WHEN** one attachment exhausts its fixed 4 MiB delivery capacity
- **THEN** only that attachment closes with `channel-client-too-slow`, while capture and other attachments continue

#### Scenario: Terminal is raw by default

- **WHEN** a user attaches with stdin on a Unix terminal and no option is given
- **THEN** that terminal is in raw mode from the attach acknowledgement, through replay, until the attachment ends, and no flag or configuration was needed

#### Scenario: Escape prefix passes a byte through

- **WHEN** the user types `Ctrl-A Ctrl-A`, and separately `Ctrl-A` followed by any other byte other than `Ctrl-C`
- **THEN** the daemon receives one literal `0x01` for the first, and exactly that following byte for the second, with no prefix and no loss of the bytes before or after them

#### Scenario: Escape prefix spans reads

- **WHEN** `Ctrl-A` is the last byte of one stdin read and its follower arrives in a later read
- **THEN** the escape is resolved from the follower alone, and the surrounding bytes keep capture order

#### Scenario: Incomplete escape at the end

- **WHEN** input ends, the connection closes, or an error ends the attachment while a `Ctrl-A` is awaiting its follower
- **THEN** that prefix is dropped and no bare `0x01` reaches the channel

#### Scenario: Exit sequence

- **WHEN** the user types `Ctrl-A Ctrl-C`
- **THEN** the attachment stops reading stdin, detaches through its ordinary close path, restores the terminal, and the process exits with status 0 once the terminal is restored; a failed restore is `internal`, not a clean exit

#### Scenario: Control bytes are data

- **WHEN** the terminal is raw and the user types `Ctrl-C`, `Ctrl-D`, `Ctrl-Z` or `Ctrl-\` without the prefix
- **THEN** each is delivered to the daemon as its byte, no signal is raised, no end-of-file is produced, and the attachment stays attached

#### Scenario: Terminal is restored

- **WHEN** an attachment ends by ordinary close, by `Ctrl-A Ctrl-C`, by a daemon or local failure, by a panic, or by `SIGINT`, `SIGTERM`, `SIGHUP` or `SIGQUIT`
- **THEN** the terminal is in exactly the mode it had before the attachment, and the signal cases end the process with status `128 + the signal number` instead of leaving a raw terminal behind

#### Scenario: Piped stdin is untouched

- **WHEN** stdin is a pipe, file, or other non-terminal, with or without `0x01` bytes in it
- **THEN** no terminal mode is read or changed, every byte reaches the daemon unchanged, and end of file still ends the attachment as before

#### Scenario: Raw mode with recording and JSONL

- **WHEN** raw mode is active together with `--record`, `--json`, or a nonempty `--tail`
- **THEN** replay still precedes live bytes, the record file still holds received bytes only, JSON mode still emits one object per payload, and escape handling applies to stdin only

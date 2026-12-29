# Spec Delta

## REMOVED Requirements

### Requirement: A Windows console is not held raw

**Reason**: A platform that behaves differently is a defect, not an accepted limitation, so Windows
reaches the same raw-console contract as Unix instead of keeping an exemption. The behaviour this
requirement described - console mode untouched, control bytes only reached the platform, no escape
prefix, no console control-event handler, end of input disconnecting the connection - is replaced by
"Raw terminal mode", "A platform-raised exit restores the mode", "Unix signals exit with their own
number" and "End of input finishes the delivery".

**Migration**: No CLI, JSON or protocol surface changes. A user who typed a line ending after every
keypress now reaches the channel without one, `Ctrl-A Ctrl-C` ends the attachment as it already did
on Unix, and end of input no longer truncates bytes the daemon had already issued.

## MODIFIED Requirements

### Requirement: Raw terminal mode

On a terminal stdin, attach SHALL hold that terminal in raw mode for the whole
attachment, acknowledgement through replay, with no way to disable it, and
SHALL restore the mode it found on every exit path where the terminal still
exists; a failed restore SHALL be `internal`, or the earlier failure where one
was reported. Non-terminal stdin SHALL never be made raw and SHALL NOT get
handlers, and its console mode SHALL NOT be read or changed.

#### Scenario: Terminal is raw by default

- **WHEN** a user attaches with stdin on a terminal, on any platform, and no option is given
- **THEN** that terminal is in raw mode from the attach acknowledgement, through replay, until the attachment ends, and no flag or configuration was needed

#### Scenario: Terminal is restored

- **WHEN** an attachment ends by ordinary close, by `Ctrl-A Ctrl-C`, by a daemon or local failure, by a panic, by a signal on Unix, or by a console control event on Windows
- **THEN** the terminal is in exactly the mode it had before the attachment, with a console that is already being destroyed scoped out by "A platform-raised exit restores the mode"

#### Scenario: Piped stdin is untouched

- **WHEN** stdin is a pipe, file, or other non-terminal, with or without `0x01` bytes in it
- **THEN** no terminal mode is read or changed, every byte reaches the daemon unchanged, and end of file still ends the attachment as before

### Requirement: Attachment notifications

An accepted `channel.attach` SHALL use its dedicated connection for daemon `channel.data`, client
`channel.input` and client `channel.inputEnd`, the first two with base64 payloads and the last with
none. Input while reserved or lent SHALL fail as `channel-lent`; after a successful lend, no queued
attachment input SHALL write to the leased port.

#### Scenario: Live daemon data

- **WHEN** captured bytes are available after an attachment starts and before any lease reservation
- **THEN** the daemon sends `channel.data` with the bound DUT, canonical channel, and base64 data

#### Scenario: Interactive client input

- **WHEN** an attached client sends `channel.input` while its channel is capturing and not reserved
- **THEN** the daemon decodes and writes its bytes to the attached channel without appending a line ending

#### Scenario: End of input is announced

- **WHEN** an attached client sends one `channel.inputEnd` notification without an id
- **THEN** the daemon answers nothing, finishes the delivery it already holds for that attachment, closes the connection, and refuses any `channel.input` that arrives after the announcement as `invalid-request` without writing it

#### Scenario: Input races lease acquisition

- **WHEN** attachment input was queued before lease reservation or arrives after reservation
- **THEN** pre-reservation queued input may finish before the close acknowledgement, later input fails as `channel-lent`, and no input writes after lend succeeds

#### Scenario: Notification connection closes

- **WHEN** the dedicated attachment connection closes
- **THEN** its subscription is removed while the daemon and other client connections continue operating

## ADDED Requirements

### Requirement: A platform-raised exit restores the mode

A terminal held raw SHALL be restored before the process ends when the platform,
rather than the user, ends the attachment, wherever that terminal still exists.
On Windows a console control event that cannot become channel data SHALL restore
the console mode it found and then let the platform's own handling proceed; a
console that is already being destroyed is not promised a restore.

#### Scenario: A Windows console control event restores the console

- **WHEN** the platform raises `Ctrl-Break`, logoff or shutdown while a Windows attachment holds the console raw and the console still exists
- **THEN** the console mode found on entry is restored before the process ends, and the process keeps the platform's own status

#### Scenario: A console interrupt is channel data

- **WHEN** the user presses `Ctrl-C` while a Windows attachment holds the console raw
- **THEN** no console control event is raised for it, `0x03` reaches the channel as data, and the attachment stays attached

### Requirement: Unix signals exit with their own number

On Unix, `SIGINT`, `SIGTERM`, `SIGHUP` and `SIGQUIT` SHALL exit the attachment
with status `128 + the signal number`, with handlers installed before the
terminal is made raw, so the mode is restored by the same exit.

#### Scenario: Unix signal exits with its number

- **WHEN** an attachment is signalled with `SIGINT`, `SIGTERM`, `SIGHUP` or `SIGQUIT` on Unix
- **THEN** the terminal is restored and the process exits with status `128 + the signal number`

### Requirement: End of input finishes the delivery

When stdin ends, attach SHALL stop sending input, announce end of input on the
attachment connection, and keep reading until the daemon closes, answers the
announcement in a way that cannot honour it, or the bounded wait expires. For a
daemon that accepts the announcement, attach SHALL deliver every byte already
issued for that attachment before exiting `0`.

#### Scenario: End of input on a pipe or file

- **WHEN** stdin is a pipe or file that reaches its end while the daemon has already issued `channel.data` bytes this process has not read
- **THEN** those bytes are written to stdout or the record file, and the process exits `0`

#### Scenario: Escape exit finishes the delivery

- **WHEN** the user types `Ctrl-A Ctrl-C` and the daemon has already issued bytes for this attachment
- **THEN** those bytes are delivered before the process exits `0` with the terminal restored

### Requirement: An announcement a daemon cannot honour still ends the attachment

When the daemon answers the announcement with `invalid-request`, attach SHALL end
without waiting for the bound, having delivered what it read, and exit `0`. When
the daemon neither closes nor answers within the bounded wait after the
announcement, attach SHALL end the same way instead of waiting without a bound.

#### Scenario: A daemon that refuses the announcement

- **WHEN** the daemon answers `channel.inputEnd` with `invalid-request` and does not close
- **THEN** attach ends without waiting for the bound, having delivered what it had read, and exits `0`

#### Scenario: A daemon that never closes still ends the attachment

- **WHEN** the daemon neither closes the connection nor answers within the bounded wait after the announcement
- **THEN** attach ends, having delivered what it had read, and exits `0` instead of waiting without a bound

### Requirement: A bound that expires inside a message is a failure

A bounded wait that expires between two messages ends the attachment as the
requirement above states. A bounded wait that expires after part of a message
has been read has seen a daemon break mid-frame, so attach SHALL fail as
`ipc-unavailable` rather than report a clean end with a dropped notification.

#### Scenario: The bound expires mid-message

- **WHEN** the bounded wait expires while a notification has been partly read
- **THEN** attach fails as `ipc-unavailable` and does not exit `0` as though the daemon had ended cleanly

### Requirement: A connection that ends without announcing delivers nothing

An attachment connection that ends without the end-of-input announcement SHALL
have its subscription removed, and SHALL receive nothing further, so a client
that dies mid-attachment leaves nothing behind.

#### Scenario: A client that dies without announcing

- **WHEN** an attached client's connection closes without having announced end of input
- **THEN** the daemon removes that attachment's subscription, delivers nothing further, and continues serving its other clients and the capture

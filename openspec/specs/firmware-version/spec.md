# firmware-version Specification

## Purpose
Define the version string the firmware carries, so a host can tell which build
it is talking to: how the string is derived from the repository state at build
time, which tag namespace names a firmware release, and that firmware code can
read it at run time.

## Requirements

### Requirement: Version on a reachable firmware tag
When the built commit is reachable from a tag whose name begins with `fw-v`, the
firmware version SHALL be that tag's `git describe` form: the tag name itself at
the tag (`fw-v0.2.0`), and `<tag>-<n>-g<sha>` when the commit is `<n>` commits
past it (`fw-v0.2.0-3-gabc1234`), with `<sha>` the first seven lowercase
hexadecimal digits of the commit. The name after the `fw-v` prefix is used as
written.

#### Scenario: Version of a tagged build
- **WHEN** the firmware is configured from a clean work tree checked out at tag `fw-v0.2.0`
- **THEN** the firmware version is `fw-v0.2.0`

#### Scenario: Version of a build past a tag
- **WHEN** the firmware is configured from a clean work tree three commits past tag `fw-v0.2.0`, at commit `abc1234def`
- **THEN** the firmware version is `fw-v0.2.0-3-gabc1234`

#### Scenario: A tag that is not a version number still counts
- **WHEN** the firmware is configured from a clean work tree checked out at tag `fw-v1.2.3-rc1`
- **THEN** the firmware version is `fw-v1.2.3-rc1`

### Requirement: Firmware tag namespace
Only tags whose name begins with `fw-v` SHALL name a firmware build. A tag
outside that namespace SHALL NOT name one, so a platform or CLI release tag
leaves the version to the version-without-a-firmware-tag rule.

#### Scenario: A tag outside the namespace is ignored
- **WHEN** the firmware is configured from a clean work tree checked out at tag `v0.2.0`, at commit `2ce9866aabb`
- **THEN** the firmware version is `0.1.0+2ce9866`, because no `fw-v*` tag reaches the commit

### Requirement: Version without a firmware tag
When the built commit is not reachable from any `fw-v*` tag, the firmware version
SHALL be `0.1.0+<sha>` where `<sha>` is the first seven lowercase hexadecimal
digits of the commit.

#### Scenario: Version of an untagged build
- **WHEN** the firmware is configured from a clean repository that has no `fw-v*` tags, at commit `2ce9866aabb`
- **THEN** the firmware version is `0.1.0+2ce9866`

### Requirement: Dirty work tree marking
When the work tree has uncommitted changes to tracked files, the firmware
version SHALL carry the suffix `-dirty`. Untracked files alone SHALL NOT mark a
build dirty.

#### Scenario: Dirty untagged build is marked
- **WHEN** the firmware is configured from an untagged work tree with a modified tracked file, at commit `2ce9866aabb`
- **THEN** the firmware version is `0.1.0+2ce9866-dirty`

#### Scenario: Dirty tagged build is marked
- **WHEN** the firmware is configured from a work tree checked out at tag `fw-v0.2.0` with a modified tracked file
- **THEN** the firmware version is `fw-v0.2.0-dirty`

#### Scenario: Dirty build past a tag is marked
- **WHEN** the firmware is configured from a work tree three commits past tag `fw-v0.2.0` with a modified tracked file
- **THEN** the firmware version is `fw-v0.2.0-3-gabc1234-dirty`

### Requirement: Version when repository metadata is unavailable
When the source tree carries no repository metadata, configuration SHALL still
succeed and the firmware version SHALL be `0.1.0+unknown`.

#### Scenario: Configure without git metadata
- **WHEN** the firmware is configured from a source tree with no repository metadata
- **THEN** configuration succeeds and the firmware version is `0.1.0+unknown`

### Requirement: Runtime availability of the version
Firmware code SHALL be able to obtain the version string at run time, and the
string it obtains SHALL be exactly the one derived when the firmware was
configured.

#### Scenario: Firmware reads its own version
- **WHEN** firmware code asks for the version string of a build configured as `fw-v0.2.0`
- **THEN** it receives `fw-v0.2.0`

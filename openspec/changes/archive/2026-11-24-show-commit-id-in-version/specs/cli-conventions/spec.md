# Spec Delta

## ADDED Requirements

### Requirement: The version line names the build

`hand --version` SHALL print exactly one line on stdout, `hand <version> (<commit>)`,
where `<version>` is the package version the root `Cargo.toml` declares and `<commit>`
is the abbreviated hash of the `HEAD` the binary was built from. A build whose source
tree held no git checkout SHALL print `hand <version>` with no parenthesised part,
because there is no commit to name and a placeholder would claim one. The line SHALL
be the same for every build of the same commit.

#### Scenario: Built from a git checkout

- **WHEN** `hand --version` runs from a binary built in a tree whose `HEAD` is commit `<sha>`
- **THEN** stdout is `hand <version> (<short>)`, where `<short>` is the abbreviated `<sha>` git prints for that tree, and nothing else is printed

#### Scenario: Built without a git checkout

- **WHEN** `hand --version` runs from a binary built from a tree with no `.git`
- **THEN** stdout is `hand <version>` with no parenthesis, and nothing else is printed

#### Scenario: Two builds of one commit

- **WHEN** the same commit is built twice
- **THEN** both binaries print the same `--version` line

#### Scenario: The help shows the same version

- **WHEN** `hand --help` runs
- **THEN** the version it shows matches the line `hand --version` prints

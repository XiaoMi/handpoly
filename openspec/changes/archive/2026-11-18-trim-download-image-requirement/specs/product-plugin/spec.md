## MODIFIED Requirements

### Requirement: The download image resolves against the document and is not read

In the unnamed shape, `download.image` SHALL be optional; when declared it SHALL be
non-empty, neither all ASCII whitespace nor absolute, and SHALL resolve against the document's
directory as `script` does, though it MAY leave it. The loader, `hand plugin check` and
`hand device setup` SHALL NOT require it to exist, because the firmware may not be built yet or
a later download may name another image. A target's `image` SHALL follow the same rule. An image
SHALL never be a package section.

#### Scenario: A relative image resolves

- **WHEN** `image` is `../fw/app.bin`, which need not exist
- **THEN** the document validates and the loader reports it resolved against the document's directory

#### Scenario: The image is absolute

- **WHEN** `image` is `/tmp/app.bin`
- **THEN** the document fails as `config-invalid` naming the document and the path

#### Scenario: The image is empty

- **WHEN** `image` is `""` or only ASCII whitespace
- **THEN** the document fails as `config-invalid` naming the document

#### Scenario: A missing image does not fail the check

- **WHEN** `hand plugin check` validates a document whose `image` names a file that does not exist
- **THEN** the check succeeds and reports the package that document's own bytes build

# Spec Delta

## MODIFIED Requirements

### Requirement: The manual states how a document overlays carriers

The manual SHALL state that a product document's `carriers` member names what carries a
channel the board's own description does not declare: an `attached` USB device wired in
when the product was packaged, or a `board` peripheral the firmware instantiates on pins
the entry names. It SHALL state what each kind of entry carries, that a `board` entry takes
effect at the board's next boot and is refused when its pins or peripheral are unavailable,
that a refusal is reported by the commands that need the document, and that `hand device
setup` publishes the document to the board. The manual SHALL NOT name an endpoint, a
stream or the control link.

#### Scenario: The overlay is documented

- **WHEN** an agent reads the manual
- **THEN** it finds the `carriers` member of the product document, what an `attached` entry and a `board` entry each carry, and that `hand device setup` publishes it

#### Scenario: A board carrier's limits are documented

- **WHEN** an agent reads the manual
- **THEN** it finds that a `board` entry takes effect at the next boot, that the board refuses it when its pins or peripheral are unavailable, and that such a channel cannot be handed to an external tool

#### Scenario: No internal term leaks

- **WHEN** an agent reads the manual
- **THEN** it finds no `endpoint`, `stream` or control-link wording in the carriers or channel sections

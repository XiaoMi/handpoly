# Spec Delta

## ADDED Requirements

### Requirement: The manual states how a document overlays carriers

The manual SHALL state that a product document declares the devices attached to a board
that the board itself cannot name, in its `carriers` member, what that member may add, and
that `hand device setup` publishes that document to the board.

#### Scenario: The overlay is documented

- **WHEN** an agent reads the manual
- **THEN** it finds the `carriers` member of the product document, what it may add, and that `hand device setup` publishes it

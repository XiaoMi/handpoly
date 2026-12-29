# Rust Source Style Spec Delta

## Purpose

Keeps Rust source readable through names and structure rather than explanatory comments, while placing behavior contracts and implementation rationale in the appropriate OpenSpec documents and retaining only essential public API documentation.

## ADDED Requirements

### Requirement: Explanations belong in OpenSpec rather than code comments

New or substantively changed Rust items SHALL contain no non-rustdoc comments. Behavior explanations SHALL live in the owning capability specification; implementation rationale, constraints and trade-offs SHALL live in OpenSpec design artifacts rather than source comments. Moving an explanation SHALL NOT turn an implementation accident into a behavior requirement.

#### Scenario: A refactor removes a necessary concurrency explanation

- **WHEN** a changed item needs an explanation of its synchronization or cancellation design that is absent from OpenSpec
- **THEN** the relevant OpenSpec document records the valid contract or rationale, and the item contains no explanatory comment

#### Scenario: A removed comment contradicts the contract

- **WHEN** an existing comment describes behavior that conflicts with the owning capability specification
- **THEN** review identifies the conflict rather than weakening the specification to justify the comment, and any runtime fix outside the approved scope requires a separate decision

### Requirement: Rustdoc is the minimum necessary public contract

Rustdoc SHALL be limited to public items whose signature does not adequately express their contract, plus concise scenario descriptions on test items. Non-test implementation items SHALL carry no rustdoc. A rustdoc item SHALL state only essential behavior or non-obvious error, panic, invariant or concurrency conditions, with valid links where needed. Rustdoc SHALL NOT restate signatures, narrate implementation history, or duplicate rationale that belongs in OpenSpec.

#### Scenario: The signature is sufficient

- **WHEN** an item's name, types and signature already convey its relevant contract
- **THEN** no rustdoc is required and redundant rustdoc is removed from an item being cleaned

#### Scenario: A public invariant is not expressed by types

- **WHEN** a public item requires a caller-visible invariant or has a non-obvious error, panic or concurrency condition
- **THEN** minimal rustdoc retains that condition, without duplicating its design rationale or adding a mandatory summary of the signature

#### Scenario: A private helper is extracted

- **WHEN** refactoring introduces a non-test private helper
- **THEN** its name and structure convey its role, it has no rustdoc, and necessary rationale is recorded in OpenSpec

#### Scenario: A regression test documents its scenario

- **WHEN** a new or changed test item carries rustdoc
- **THEN** it is a concise description of the scenario the test exercises, without duplicating the rationale or contract text that belongs in OpenSpec

### Requirement: Source-style enforcement respects the approved change boundary

Repository agent guidance SHALL use the same comment and rustdoc policy. A scoped cleanup SHALL apply it to its named items, directly affected helpers and newly changed test items without requiring unrelated source edits. Repository-wide removal of legacy comments SHALL remain outside a scoped refactor unless separately approved.

#### Scenario: Only a few hotspots are approved for cleanup

- **WHEN** a change names specific functions for refactoring and source-style cleanup
- **THEN** their affected code follows the policy, unrelated legacy comments remain outside that change, and review does not claim repository-wide compliance

#### Scenario: Agent guidance is updated

- **WHEN** the repository's Rust comment guidance is revised
- **THEN** it directs future edits to keep explanations in OpenSpec and public rustdoc minimal, without changing unrelated guidance or global agent configuration

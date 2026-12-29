# Spec Delta

## ADDED Requirements

### Requirement: A channel locator's spelling

A channel locator SHALL be the text `serial:<n>` or `swd:<n>`, where `<n>` is a decimal
number with no leading zero that fits an unsigned 16-bit integer. No other text is a
locator, so a reading end SHALL refuse a value that is not one instead of naming a channel
by it. The spelling is the locator's whole wire form: it travels as that text and nothing
else.

#### Scenario: A locator names a kind and a number

- **WHEN** either end reads the locator `serial:4`
- **THEN** it is a locator of kind `serial` and number 4, whatever channels a board has

#### Scenario: A malformed locator is not a locator

- **WHEN** either end reads `serial:00`, `swd:01`, `serial:`, `uart:0` or `serial:65536`
- **THEN** it is not a locator, and the reading end refuses it rather than naming a channel by it

#### Scenario: The spelling is the wire form

- **WHEN** either end encodes the locator `swd:0`
- **THEN** it writes the text `swd:0`, the same bytes a locator has always been written as

### Requirement: A channel locator's order

Locator order SHALL be numeric within a kind, with every `serial:` locator before every
`swd:` locator, so `serial:9` precedes `serial:10` and `serial:10` precedes `swd:0`. Every
surface that lists channels - a channel listing and a lend result - SHALL use that order.

#### Scenario: Order is numeric, not lexicographic

- **WHEN** either end orders the locators `serial:2`, `serial:10` and `swd:0`
- **THEN** the order is `serial:2`, `serial:10` and then `swd:0`

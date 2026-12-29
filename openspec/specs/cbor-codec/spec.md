# cbor-codec Specification

## Purpose
Define the CBOR implementation this firmware can rely on: which library and
version it comes from, which CBOR features it accepts, and the build
constraints that keep it small enough for the device. It says nothing about how
any protocol uses CBOR.

## Requirements

### Requirement: Pinned CBOR implementation
The firmware SHALL build its CBOR support from QCBOR v1.6.1, vendored as the
`lib/qcbor` submodule pinned to that release. Vendored sources SHALL NOT be
patched locally: the build consumes them as published.

#### Scenario: Vendored tree is unmodified
- **WHEN** the firmware is configured and built
- **THEN** `lib/qcbor` is at the v1.6.1 commit and its work tree reports no modified files

### Requirement: Accepted CBOR subset
CBOR decode SHALL accept exactly: one data item using definite lengths, built
from integers, byte strings, text strings, arrays, maps, `false`, `true` and
`null`. CBOR decode SHALL reject floating-point values, tagged values, breaks,
and indefinite-length strings, arrays and maps with an error, and SHALL NOT
accept, convert or re-encode them.

#### Scenario: Permitted items round-trip
- **WHEN** a definite-length map holding a byte string, a text string, an integer, `true`, `false` and `null` is encoded and then decoded
- **THEN** decoding succeeds and returns the same items and values

#### Scenario: A definite-length array round-trips
- **WHEN** a definite-length array of two integers is encoded and then decoded
- **THEN** decoding succeeds and returns both elements in order

#### Scenario: Floats are rejected
- **WHEN** a floating-point value is decoded
- **THEN** decoding reports an error instead of returning a number

#### Scenario: Tags are rejected
- **WHEN** a well-formed tagged value is decoded
- **THEN** decoding reports an error instead of returning the tagged item

#### Scenario: Indefinite lengths are rejected
- **WHEN** an indefinite-length array, map or string is decoded
- **THEN** decoding reports an error

#### Scenario: A break is rejected on its own
- **WHEN** a payload consisting of a bare break is decoded
- **THEN** decoding reports an error

#### Scenario: Trailing bytes are rejected
- **WHEN** a payload holds one well-formed data item followed by an extra byte
- **THEN** decoding reports an error instead of returning the item

### Requirement: Codec build constraints
The CBOR codec SHALL be compiled optimized for size and SHALL NOT introduce a
floating-point or math-library dependency into the firmware image.

#### Scenario: Image carries no codec float dependency
- **WHEN** the firmware image is linked and the codec's objects are inspected
- **THEN** they reference no math-library or floating-point helper symbol

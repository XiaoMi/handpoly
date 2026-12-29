# control-link canonical fixtures

Twenty byte vectors that pin the board control-link wire protocol described in
`openspec/specs/control-link/spec.md`. Each vector is one **whole frame**, not a
bare payload:

```
00 | <COBS-encoded CBOR payload> | 00
```

The vectors are part of the reviewed contract. They are composed from the pinned
values below by `scripts/generate-control-link-fixtures.py`, never captured from a
live board, so either end can compare its encoder against them byte for byte.
No `.bin` file is committed: tests and the firmware's `hand-test` target
generate the bytes at test time into temporary or build directories.

## Framing and encoding

- `0x00` begins and ends every frame. An empty frame (two adjacent delimiters) is
  ignored by the receiver and has no vector here.
- The payload between the delimiters is Consistent Overhead Byte Stuffing (COBS)
  of exactly one CBOR item. COBS removes every `0x00` so the delimiter cannot
  appear inside a frame.
- A COBS code byte says how far the next `0x00` was: `value - 1` data bytes follow
  it. Where a payload byte was `0x00`, the code byte of the following block takes
  its place. The last block is not followed by a `0x00` in the payload: its code
  byte still precedes it, and the closing delimiter ends the block, so a decoder
  must not expect, and an encoder must not write, a trailing `0x00` for it.
- The CBOR subset is definite-length only — integers, byte strings, text strings,
  arrays, maps, `false`, `true`, `null`; no indefinite length, break, tag or float.
  Integers use their shortest form and map keys appear in the order the spec lists
  the message's fields.

Every vector stays inside the 4608-byte frame limit; the largest is
`put.req.bin` at 4191 bytes, whose `data` member is one whole block. The two
block-sized sections pin values and structure rather than a per-byte table, because
their payload is mostly file data that the generator's `--check` and the crate's
`vectors` test compare byte for byte.

## ping.req.bin — a `ping` request, 20 bytes

```
0012a262696401666d6574686f646470696e6700
```

Pinned values: request `id` `1`, method `ping`, no `params`.

| Bytes | Meaning |
| --- | --- |
| `00` | opening delimiter |
| `12` | COBS code `0x12` = 18: the next block is the whole 17-byte payload, which holds no `0x00` |
| `a2` | map, 2 pairs |
| `62 69 64` | text(2) `id` |
| `01` | unsigned integer `1` |
| `66 6d 65 74 68 6f 64` | text(6) `method` |
| `64 70 69 6e 67` | text(4) `ping` |
| `00` | closing delimiter |

No `params` member: the method runs with no arguments, exactly as if an empty map
had been sent. The envelope's key order puts `id` first, then `method`.

## pong.res.bin — a `ping` result, 113 bytes

```
004ea26269640166726573756c74a56870726f746f636f6c01686669726d776172656d302e312e302b666978747572656568775f6964704444384646344231393039353538333566757074696d651b010102011d12d6876a6d705f72756e74696d65a16968656172746265617419109200
```

Pinned values: response `id` `1`; result `protocol` `1`, `firmware`
`0.1.0+fixture`, `hw_id` `DD8FF4B190955835`, `uptime` 4296201863 and
`mp_runtime` a map whose only key is `heartbeat` `4242`.

| Bytes | Meaning |
| --- | --- |
| `00` | opening delimiter |
| `4e` | COBS code `0x4e` = 78 standing where the payload byte `0x00` was: `uptime`'s first byte; the next block is 77 bytes |
| `a2` | map, 2 pairs |
| `62 69 64` | text(2) `id` |
| `01` | unsigned integer `1` |
| `66 72 65 73 75 6c 74` | text(6) `result` |
| `a5` | map, 5 pairs |
| `68 70 72 6f 74 6f 63 6f 6c` | text(8) `protocol` |
| `01` | unsigned integer `1` |
| `68 66 69 72 6d 77 61 72 65` | text(8) `firmware` |
| `6d 30 2e 31 2e 30 2b 66 69 78 74 75 72 65` | text(13) `0.1.0+fixture` |
| `65 68 77 5f 69 64` | text(5) `hw_id` |
| `70 44 44 38 46 46 34 42 31 39 30 39 35 35 38 33 35` | text(16) `DD8FF4B190955835` |
| `66 75 70 74 69 6d 65` | text(6) `uptime` |
| `1b` | unsigned integer, 8 bytes follow |
| `01` | COBS code `0x01` = 1 standing where the first of those 8 bytes, `0x00`, was: the next block is empty |
| `01` | COBS code `0x01` = 1 standing where the second of those 8 bytes, `0x00`, was: the next block is empty |
| `02 01` | COBS code `0x02` = 2 and its one data byte `0x01`, the fourth of those 8 bytes; the `0x00` after it becomes the next code byte |
| `1d` | COBS code `0x1d` = 29 standing where the fifth of those 8 bytes, `0x00`, was; the last block is 28 bytes |
| `12 d6 87` | the remaining 3 bytes: `0x000000010012d687` = 4296201863 |
| `6a 6d 70 5f 72 75 6e 74 69 6d 65` | text(10) `mp_runtime` |
| `a1` | map, 1 pair |
| `69 68 65 61 72 74 62 65 61 74` | text(9) `heartbeat` |
| `19 10 92` | unsigned integer, 2 bytes: `0x1092` = 4242 |
| `00` | closing delimiter |

`0.1.0+fixture` is a literal, not a build's version string: the version-string
convention constrains what a board reports, and a vector pins bytes.

## describe.req.bin — a `board.describe` request, 30 bytes

```
001ca262696401666d6574686f646e626f6172642e646573637269626500
```

| Bytes | Meaning |
| --- | --- |
| `00` | opening delimiter |
| `1c` | COBS code `0x1c` = 28: the next block is the whole 27-byte payload; it holds no `0x00` |
| `a2` | map, 2 pairs |
| `62 69 64` | text(2) `id` |
| `01` | unsigned integer `1` |
| `66 6d 65 74 68 6f 64` | text(6) `method` |
| `6e 62 6f 61 72 64 2e 64 65 73 63 72 69 62 65` | text(14) `board.describe` |
| `00` | closing delimiter |

No `params` member: the method runs with no arguments, exactly as if an empty map
had been sent.

## describe.res.bin — a `board.describe` result, 220 bytes

```
0079a26269640166726573756c74a365626f6172646c68616e645f72703233353462686368616e6e656c7382a3676368616e6e656c6873657269616c3a30697472616e73706f7274647561727468656e64706f696e74a56474797065637573626664657669636568617474616368656469696e746572666163656163766964191a86637069641955d5a3676368616e6e656c657377643a30697472616e73706f7274647561727468656e64706f696e74a36474797065637573626664657669636565626f61726469696e746572666163650467726566757365648000
```

Pinned values: response `id` `1`; result `board` `hand_rp2354b`,
`channels` an array of two declarations and `refused` an empty array - the
fixture board refused no carrier, and nothing refused is an empty array, not an
absent member. Each declaration carries `channel`, `transport`, `endpoint` in
that order; the endpoint carries `type`, `device`, `interface`, then `vid` and
`pid` for an `attached` device. A `board` device carries no identity members,
and an absent optional member is omitted rather than written as `null`.

| Bytes | Meaning |
| --- | --- |
| `00` | opening delimiter |
| `79` | COBS code `0x79` = 121: the next block is the 120 payload bytes up to the first `0x00` |
| `a2` | map, 2 pairs |
| `62 69 64` | text(2) `id` |
| `01` | unsigned integer `1` |
| `66 72 65 73 75 6c 74` | text(6) `result` |
| `a3` | map, 3 pairs |
| `65 62 6f 61 72 64` | text(5) `board` |
| `6c 68 61 6e 64 5f 72 70 32 33 35 34 62` | text(12) `hand_rp2354b` |
| `68 63 68 61 6e 6e 65 6c 73` | text(8) `channels` |
| `82` | array, 2 items |
| `a3` | map, 3 pairs |
| `67 63 68 61 6e 6e 65 6c` | text(7) `channel` |
| `68 73 65 72 69 61 6c 3a 30` | text(8) `serial:0` |
| `69 74 72 61 6e 73 70 6f 72 74` | text(9) `transport` |
| `64 75 61 72 74` | text(4) `uart` |
| `68 65 6e 64 70 6f 69 6e 74` | text(8) `endpoint` |
| `a5` | map, 5 pairs |
| `64 74 79 70 65` | text(4) `type` |
| `63 75 73 62` | text(3) `usb` |
| `66 64 65 76 69 63 65` | text(6) `device` |
| `68 61 74 74 61 63 68 65 64` | text(8) `attached` |
| `69 69 6e 74 65 72 66 61 63 65` | text(9) `interface` |
| `61` | COBS code `0x61` = 97 standing where the payload byte `0x00` was: `interface`'s value `0`; the last block is 96 bytes |
| `63 76 69 64` | text(3) `vid` |
| `19 1a 86` | unsigned integer, 2 bytes: `0x1a86` = 6790 |
| `63 70 69 64` | text(3) `pid` |
| `19 55 d5` | unsigned integer, 2 bytes: `0x55d5` = 21973 |
| `a3` | map, 3 pairs |
| `67 63 68 61 6e 6e 65 6c` | text(7) `channel` |
| `65 73 77 64 3a 30` | text(5) `swd:0` |
| `69 74 72 61 6e 73 70 6f 72 74` | text(9) `transport` |
| `64 75 61 72 74` | text(4) `uart` |
| `68 65 6e 64 70 6f 69 6e 74` | text(8) `endpoint` |
| `a3` | map, 3 pairs |
| `64 74 79 70 65` | text(4) `type` |
| `63 75 73 62` | text(3) `usb` |
| `66 64 65 76 69 63 65` | text(6) `device` |
| `65 62 6f 61 72 64` | text(5) `board` |
| `69 69 6e 74 65 72 66 61 63 65` | text(9) `interface` |
| `04` | unsigned integer `4` |
| `67 72 65 66 75 73 65 64` | text(7) `refused` |
| `80` | array, 0 items |
| `00` | closing delimiter |

Both pinned endpoints are `usb`: the `control` endpoint shape and the stream
requests and frames it serves are pinned by the five stream vectors below.

## stream-open.req.bin — a `stream.open` request, 43 bytes

```
0028a362696402666d6574686f646b73747265616d2e6f70656e66706172616d73a16673747265616d0100
```

Pinned values: request `id` `2`, method `stream.open`; `params` `stream` `0`. The
`control` endpoint declares streams by number and this request opens the one the
host will address.

| Bytes | Meaning |
| --- | --- |
| `00` | opening delimiter |
| `28` | COBS code `0x28` = 40: the next block runs to the payload's end, whose last byte is the `0x00` of the `stream` value `0` |
| `a3` | map, 3 pairs |
| `62 69 64` | text(2) `id` |
| `02` | unsigned integer `2` |
| `66 6d 65 74 68 6f 64` | text(6) `method` |
| `6b 73 74 72 65 61 6d 2e 6f 70 65 6e` | text(11) `stream.open` |
| `66 70 61 72 61 6d 73` | text(6) `params` |
| `a1` | map, 1 pair |
| `66 73 74 72 65 61 6d` | text(6) `stream` |
| `01` | COBS code `0x01` = 1 standing where the payload byte `0x00` — the `stream` value `0` — was; the last block is empty, so no trailing delimiter is written for it |
| `00` | closing delimiter |

## stream-open.res.bin — a `stream.open` result, 44 bytes

```
002aa26269640266726573756c74a2697472616e73706f72746475617274666672616d657365627974657300
```

Pinned values: response `id` `2`; result `transport` `uart` and `frames` `bytes`,
in the order the `stream.open` result requirement lists them.

| Bytes | Meaning |
| --- | --- |
| `00` | opening delimiter |
| `2a` | COBS code `0x2a` = 42: the next block is the whole 41-byte payload; it holds no `0x00` |
| `a2` | map, 2 pairs |
| `62 69 64` | text(2) `id` |
| `02` | unsigned integer `2` |
| `66 72 65 73 75 6c 74` | text(6) `result` |
| `a3` | map, 3 pairs |
| `69 74 72 61 6e 73 70 6f 72 74` | text(10) `transport` |
| `64 75 61 72 74` | text(4) `uart` |
| `66 66 72 61 6d 65 73` | text(6) `frames` |
| `62 79 74 65 73` | text(5) `bytes` |
| `00` | closing delimiter |

## stream-configure.req.bin — a `stream.configure` request, 97 bytes

```
002da362696403666d6574686f647073747265616d2e636f6e66696775726566706172616d73a56673747265616d0c69626175645f726174651a0301c22369646174615f626974730866706172697479646e6f6e656973746f705f626974730100
```

Pinned values: request `id` `3`, method `stream.configure`; `params` `stream` `0`
beside the coding members `baud_rate` 115200, `data_bits` 8, `parity` `none` and
`stop_bits` 1, flat in the params map and in the order the coding is listed. The
parity carries the product document's spelling, not the CDC code; the coding
members travel at the same level as `stream`, like `stream.open`'s and
`stream.write`'s members.

| Bytes | Meaning |
| --- | --- |
| `00` | opening delimiter |
| `2d` | COBS code `0x2d` = 45: the next block runs 44 bytes to the payload byte `0x00` — the `stream` value `0` — which the code stands in for |
| `a3` | map, 3 pairs |
| `62 69 64` | text(2) `id` |
| `03` | unsigned integer `3` |
| `66 6d 65 74 68 6f 64` | text(6) `method` |
| `70 73 74 72 65 61 6d 2e 63 6f 6e 66 69 67 75 72 65` | text(16) `stream.configure` |
| `66 70 61 72 61 6d 73` | text(6) `params` |
| `a5` | map, 5 pairs |
| `66 73 74 72 65 61 6d` | text(6) `stream` |
| `0c` | COBS code `0x0c` = 12: the next block runs 11 bytes — text(9) `baud_rate` and the `1a` marker — to the `0x00` of the baud value `115200` |
| `69 62 61 75 64 5f 72 61 74 65 1a` | text(9) `baud_rate`, then the uint32 marker |
| `03` | COBS code `0x03` = 3: the next block runs 2 bytes — the baud's `01 c2` — to its `0x00` last byte; `115200` is `0x0001c200` |
| `01 c2` | the middle bytes of the baud value `115200` |
| `23` | COBS code `0x23` = 35: the final block runs 34 bytes to the payload's end, which holds no `0x00` |
| `69 64 61 74 61 5f 62 69 74 73 08` | text(9) `data_bits`, unsigned integer `8` |
| `66 70 61 72 69 74 79 64 6e 6f 6e 65` | text(6) `parity`, text(4) `none` |
| `69 73 74 6f 70 5f 62 69 74 73 01` | text(9) `stop_bits`, unsigned integer `1` |
| `00` | closing delimiter |

## stream-configure.res.bin — the answer to that configure, 16 bytes

```
000ea26269640366726573756c74a000
```

Pinned values: response `id` `3`; the result is an empty map, which is the whole
`stream.configure` result: the coding took effect and carries nothing back.

| Bytes | Meaning |
| --- | --- |
| `00` | opening delimiter |
| `0e` | COBS code `0x0e` = 14: the next block is the whole 13-byte payload, which holds no `0x00` |
| `a2` | map, 2 pairs |
| `62 69 64` | text(2) `id` |
| `03` | unsigned integer `3` |
| `66 72 65 73 75 6c 74` | text(6) `result` |
| `a0` | map, 0 pairs |
| `00` | closing delimiter |

## stream-data.bin — a `stream.data` frame, 40 bytes

```
001ca3666d6574686f646b73747265616d2e646174616673747265616d0a64646174614361626300
```

Pinned values: `method` `stream.data`, `stream` `0`, `data` the three bytes
`abc`. The frame carries **no `id`**: it is routed by its `stream` member, is
never an answer, and must not complete any request.

| Bytes | Meaning |
| --- | --- |
| `00` | opening delimiter |
| `1c` | COBS code `0x1c` = 28: the next block is 27 bytes, ending where the payload byte `0x00` — the `stream` value `0` — was |
| `a3` | map, 3 pairs |
| `66 6d 65 74 68 6f 64` | text(6) `method` |
| `6b 73 74 72 65 61 6d 2e 64 61 74 61` | text(12) `stream.data` |
| `66 73 74 72 65 61 6d` | text(6) `stream` |
| `0a` | COBS code `0x0a` = 10 standing where the payload byte `0x00` was: the last block is 9 bytes |
| `64 64 61 74 61` | text(5) `data` |
| `43` | byte string, 3 bytes follow |
| `61 62 63` | the bytes `abc` |
| `00` | closing delimiter |

## error.res.bin — `invalid-params` answer, 66 bytes

```
0040a262696401656572726f72a2646b696e646e696e76616c69642d706172616d73676d65737361676576706172616d733a2065787065637465642061206d617000
```

Pinned values: the answer to a `ping` request with `id` `1` whose `params` is text
instead of a map; response `id` `1`, error kind `invalid-params`, message
`params: expected a map`.

| Bytes | Meaning |
| --- | --- |
| `00` | opening delimiter |
| `40` | COBS code `0x40` = 64: the next block is the whole 63-byte payload, which holds no `0x00` |
| `a2` | map, 2 pairs |
| `62 69 64` | text(2) `id` |
| `01` | unsigned integer `1` |
| `65 65 72 72 6f 72` | text(5) `error` |
| `a2` | map, 2 pairs |
| `64 6b 69 6e 64` | text(4) `kind` |
| `6e 69 6e 76 61 6c 69 64 2d 70 61 72 61 6d 73` | text(14) `invalid-params` |
| `67 6d 65 73 73 61 67 65` | text(7) `message` |
| `76 70 61 72 61 6d 73 3a 20 65 78 70 65 63 74 65 64 20 61 20 6d 61 70` | text(22) `params: expected a map` |
| `00` | closing delimiter |

## put.req.bin — the first block of a `fs.put`, 4191 bytes

```
0044a362696401666d6574686f646666732e70757466706172616d73a46470617468732f70726f647563742f616374696f6e732e70796473697a65191f40666f6666736574086464617461591001ff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ff00
```

Pinned values: request `id` `1`, method `fs.put`; `params` `path`
`/product/actions.py`, `size` 8000, `offset` 0 and `data`, the first 4096 bytes of
the file the transfer vectors address.

The `data` member is exactly 4096 bytes and the whole frame stays inside the
4608-byte limit, so the block size and the frame ceiling are pinned by bytes. Its
4096 bytes are every value from `0x00` to `0xFF` repeated sixteen times, which
puts `0x00` throughout the member: the COBS codes after the byte-string header are
part of the vector, not an artifact of a smooth run. No byte table follows, here
or in the other block-sized section, because the payload is mostly file data;
`generate-control-link-fixtures.py --check` and the crate's `vectors` test
compare it byte for byte.

## put.res.bin — the answer to that block, 41 bytes

```
001ca26269640166726573756c74a26b6e6578745f6f666673657419100b68636f6d706c657465f400
```

Pinned values: response `id` `1`; result `next_offset` 4096 and `complete`
`false`, so the first block of an 8000-byte file leaves 3904 bytes to send. The
answer is complete only when `next_offset` reaches the file's `size`.

## get.req.bin — a `fs.get` request for the file's tail, 72 bytes

```
003ea362696402666d6574686f646666732e67657466706172616d73a36470617468732f70726f647563742f616374696f6e732e7079666f6666736574191008636c656e190f4000
```

Pinned values: request `id` `2`, method `fs.get`; `params` `path`
`/product/actions.py`, `offset` 4096 and `len` 3904 — the tail read of the
`fs.get` scenarios, where the reply is shorter than the requested length because
the file ends.

## get.res.bin — the answer to that read, 3966 bytes

```
0016a26269640266726573756c74a36464617461590f40ff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ffff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfe02ff570102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f6473697a65191f406b6e6578745f6f6666736574191f4000
```

Pinned values: response `id` `2`; result `data` the file's last 3904 bytes,
`size` 8000 and `next_offset` 8000.

`data` is one block, not the whole file: a read of 3904 bytes at offset 4096 of an
8000-byte file returns 3904 bytes, and `next_offset` equals `size`, which is where
the host stops asking. The bytes are the same pattern the `fs.put` vector
uploads, so a host that writes a file and reads it back can compare them.

## list.req.bin — a `fs.list` request with no filter, 23 bytes

```
0015a262696403666d6574686f646766732e6c69737400
```

Pinned values: request `id` `3`, method `fs.list`, no `params` member at all.

The member is absent rather than an empty map: a request that filters by nothing
carries nothing, and the frame is 23 bytes because of it.

## list.res.bin — a `fs.list` result with two entries, 87 bytes

```
0055a26269640366726573756c74a167656e747269657382a26470617468732f70726f647563742f616374696f6e732e70796473697a65191f40a264706174686e2f70726f647563742f616c6961736473697a65187800
```

Pinned values: response `id` `3`; result `entries`, an array of two maps, each
with `path` and `size`: `/product/actions.py` at 8000 bytes and `/product/alias`
at 120 bytes.

The order is the contract's, not the store's: entries are sorted by `path` bytes
ascending, so `/product/actions.py` precedes `/product/alias`. A board that
reports more files than one frame carries sends a prefix of this order, never a
different one.

## remove.req.bin — a `fs.remove` request, 58 bytes

```
0038a362696404666d6574686f646966732e72656d6f766566706172616d73a16470617468732f70726f647563742f616374696f6e732e707900
```

Pinned values: request `id` `4`, method `fs.remove`; `params` `path`
`/product/actions.py`. The path is the only member: removal names the file and
nothing else.

## remove.res.bin — a `fs.remove` result, 16 bytes

```
000ea26269640466726573756c74a000
```

Pinned values: response `id` `4`; result `a0`, the empty map.

Success says nothing beyond the envelope, because the request succeeds whether or
not a published file was there.

## path-invalid.res.bin — a `path-invalid` answer, 85 bytes

```
0053a262696405656572726f72a2646b696e646c706174682d696e76616c6964676d657373616765782a706174683a202f70726f647563742f2f616c6961732068617320616e20656d707479207365676d656e7400
```

Pinned values: response `id` `5`, error kind `path-invalid`, message
`path: /product//alias has an empty segment`.

This is the answer to a `fs.remove` whose path has an empty segment. It is not
`invalid-params`: a rejected path has its own kind, so a caller can tell a bad
path from a bad parameter without reading `message`.

## invalid-indefinite.bin — the negative vector, 22 bytes

```
0014a262696401666d6574686f647f6470696e67ff00
```

This is the `ping` request with `method` as an **indefinite-length** text string.
It is valid CBOR but outside the permitted subset, so a conforming decoder must
fail it as `malformed-frame`. It carries no expected response bytes.

| Bytes | Meaning |
| --- | --- |
| `00` | opening delimiter |
| `14` | COBS code `0x14` = 21: the next block is the whole 19-byte payload; `0xff` is not a delimiter |
| `a2` | map, 2 pairs |
| `62 69 64` | text(2) `id` |
| `01` | unsigned integer `1` |
| `66 6d 65 74 68 6f 64` | text(6) `method` |
| `7f` | indefinite-length text string begins (banned) |
| `64 70 69 6e 67` | its one definite chunk: text(4) `ping` |
| `ff` | break, closing the indefinite string (banned) |
| `00` | closing delimiter |

The generator splices this one from the definite `ping` payload — it
writes only definite lengths — and the splice is asserted against the pinned
values rebuilt in indefinite form, so it is ordered by the intended violation
and not by accident.

## Generating the vectors

The Python 3 standard library is the only requirement: no third-party package
and no virtual environment. From the repository root:

```
python3 scripts/generate-control-link-fixtures.py --write <dir>   # compose every vector into <dir>
python3 scripts/generate-control-link-fixtures.py --check <dir>   # compare <dir> and print digests
```

`--write <dir>` creates `<dir>` when absent and writes every vector into it; it
refuses to write into this fixture source directory. `--check <dir>` compares
the named directory against the pinned values in memory and prints
`<name>  <sha256>` per vector in the order above; it exits non-zero on the
first missing or mismatching vector, so a firmware-side report can quote a
digest instead of bytes.

Current digests:

```
ping.req.bin  6b5693c402ce391776d2f1375cbdfabc179a9d844ebc73592315f4d726aed2d2
pong.res.bin  c72a3a6508e09e2ac219a12ce614fc01796356a392efcc3e075e9f727ea49db1
describe.req.bin  3d1322c446b003901f622a7fae239c00cdecf48a5ef05f68f27e643ec17de9a6
describe.res.bin  afea18610c75cd9a1cace93d3fdff7f37dbba8e7ed91755584c7131d745fe3d6
stream-open.req.bin  2aaa3a25a1ffdc8e91db2769b8be25042ba8aab132e3895dbfbad0a1d70439ca
stream-open.res.bin  cca820355ef28034e144a2963be35181d8c6fa83c7c431eaee5ac8ddc764c122
stream-configure.req.bin  bcfd2c62af060c790446ca3284375042346bb2e4b052ad00200f09aa497c235f
stream-configure.res.bin  1646e0889cc65a8c4a506ce5b8025c1ffa26047533ead0f7ca58494d80de430b
stream-data.bin  2723b0c0b35a40c263a1329875f2e0e007c495d3299375c2fec18c22abdc36c9
error.res.bin  ee85cb198921915e5e0a5103f6b4d374ba2143b999068a4fdf4bbffaaf75ed50
put.req.bin  6d8696f709077a1a95961ab6674632377f8242ac964f9db328450b09fb1a90f8
put.res.bin  24f4fe6f050bcf8fb654d2c5953c1b6043ae4379990944f650f98636ee760a96
get.req.bin  fc2e4c5969862e4aba75cfdb940aa70cf32dcfd3517f3fca3b0edf0f91f981ac
get.res.bin  abc3458a8f1993fae55f747250137f8d89c98f2cfcb2cb8c6879c25ebca1d853
list.req.bin  a4506911e582300c6ccebcdbcd0e26ba47d701ce307f68832ac390c205e4f897
list.res.bin  bcc3d7b99620f016be32d265f27f61064895bf3b386f51b530ab822343ac0a03
remove.req.bin  91aebbbcb3f6500d5865278f2b7a09f03f61da82fc1070fc80a0e6f6f556adfc
remove.res.bin  d968c8efa2325103f331aa2e5b0cd25217c2c1bf516bb552e64f5761a6fa21eb
path-invalid.res.bin  32907fb1592168862b9a226ae30a30e4a3d50201a973ee3c77abb1e003edb8a6
invalid-indefinite.bin  c2ff1050bc62b03232df7c787bfd6d2bad415db595205b07484a62e80b508469
```

## Provenance

The definition and the fixtures live only in this repository:
`openspec/specs/control-link/spec.md` is the authoritative description of the
protocol, and `scripts/generate-control-link-fixtures.py` holds the pinned
values and composes the vectors; this directory documents them. Firmware
development and integration generate the bytes from that path in place: the
`firmware/` tree reads it in place and keeps no local copy and no snapshot, so
a change here reaches both ends with nothing to re-sync.

//! Consistent Overhead Byte Stuffing.
//!
//! The framing layer needs a payload encoding that never emits the `0x00`
//! delimiter. COBS reserves one code byte per block: `code - 1` data bytes
//! follow it, and the code byte takes the place an interior `0x00` would have
//! had. The last block is not followed by a `0x00`; the closing delimiter ends
//! it, so neither encoder nor decoder may add or expect one.

/// Largest block a single code byte can describe.
pub(crate) const MAX_BLOCK: usize = 254;

/// A COBS decoding fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// A code byte is `0`, which cannot address any data.
    ZeroCodeByte,
    /// A code byte promises more data than the block holds.
    Truncated,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::ZeroCodeByte => f.write_str("COBS code byte is zero"),
            Error::Truncated => f.write_str("COBS block is truncated"),
        }
    }
}

impl std::error::Error for Error {}

/// Encode `payload` so that no `0x00` survives.
pub fn encode(payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8];
    let mut code_index = 0;
    let mut code = 1u8;

    for &byte in payload {
        if byte == 0 {
            out[code_index] = code;
            code_index = out.len();
            out.push(0);
            code = 1;
        } else {
            out.push(byte);
            code += 1;
            if usize::from(code - 1) == MAX_BLOCK {
                out[code_index] = 0xFF;
                code_index = out.len();
                out.push(0);
                code = 1;
            }
        }
    }

    out[code_index] = code;
    out
}

/// Decode one COBS block sequence.
pub fn decode(encoded: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(encoded.len());
    let mut index = 0;

    while index < encoded.len() {
        let code = encoded[index];
        index += 1;
        if code == 0 {
            return Err(Error::ZeroCodeByte);
        }

        let length = usize::from(code - 1);
        if index + length > encoded.len() {
            return Err(Error::Truncated);
        }
        out.extend_from_slice(&encoded[index..index + length]);
        index += length;

        // A full block is followed immediately by the next code byte, not by
        // an implicit zero, and the final block has no zero after it.
        if code != 0xFF && index < encoded.len() {
            out.push(0);
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{decode, encode, Error};

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(hand_test_support::fixtures::control_link_fixtures().join(name))
            .expect("fixture is readable")
    }

    fn payload_of(frame: &[u8]) -> Vec<u8> {
        decode(&frame[1..frame.len() - 1]).expect("frame body is COBS")
    }

    /// One row per payload shape: the block holds no delimiter byte, decodes back
    /// to the payload, and where the standard or a fixture pins it, is exactly
    /// these bytes.
    #[test]
    fn payloads_encode_to_their_blocks_and_round_trip() {
        // A full block is `0xFF`, its 254 data bytes, then the final block's code.
        let mut full_block = vec![0xFF];
        full_block.extend(std::iter::repeat_n(0xAA_u8, 254));
        full_block.push(0x01);

        type Case = (&'static str, Vec<u8>, Option<Vec<u8>>);

        let mut cases: Vec<Case> = vec![
            ("an interior zero", vec![0x01, 0x00, 0x02, 0x00, 0x03], None),
            ("an empty payload", Vec::new(), Some(vec![0x01])),
            ("a full block", vec![0xAA; 254], Some(full_block)),
        ];
        for name in [
            "ping.req.bin",
            "pong.res.bin",
            "error.res.bin",
            "invalid-indefinite.bin",
        ] {
            let frame = fixture(name);
            let body = frame[1..frame.len() - 1].to_vec();
            let payload = payload_of(&frame);
            assert!(
                payload.len() < frame.len(),
                "case {name}: the payload is smaller than its frame"
            );
            cases.push((name, payload, Some(body)));
        }

        for (case, payload, expected) in cases {
            let encoded = encode(&payload);
            assert!(
                !encoded.contains(&0),
                "case {case}: no delimiter byte survives"
            );
            assert_eq!(
                decode(&encoded),
                Ok(payload),
                "case {case}: the payload round-trips"
            );
            if let Some(expected) = expected {
                assert_eq!(encoded, expected, "case {case}: the exact block bytes");
            }
        }
        assert_eq!(
            encode(&payload_of(&fixture("pong.res.bin"))).len(),
            111,
            "case pong.res.bin: the block is 111 bytes"
        );
    }

    /// One row per decoding fault: a code byte that addresses nothing, and a code
    /// byte that promises more data than its block holds.
    #[test]
    fn a_bad_block_is_refused_by_its_fault() {
        for (case, encoded, expected) in [
            ("a zero code byte", vec![0x00, 0x01], Error::ZeroCodeByte),
            (
                "a block longer than its data",
                vec![0x05, 0x01],
                Error::Truncated,
            ),
        ] {
            assert_eq!(decode(&encoded), Err(expected), "case {case}: the fault");
        }
    }
}

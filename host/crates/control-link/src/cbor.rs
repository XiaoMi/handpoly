//! The control link's payload subset, implemented over `minicbor`.
//!
//! The permitted values, canonical encoding rules and rejected forms are defined
//! by `openspec/specs/control-link/spec.md`; this module implements that
//! definition instead of restating it. `minicbor` provides the scalar encoding,
//! and every decode fault leaves as this crate's single malformed-frame class.

use minicbor::data::Type;
use minicbor::decode::Decoder;
use minicbor::encode::{Encoder, Write};

/// `minicbor` is used without its `alloc` feature, so the byte sink is local.
struct VecWriter(Vec<u8>);

impl Write for VecWriter {
    type Error = std::convert::Infallible;

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.0.extend_from_slice(bytes);
        Ok(())
    }
}

/// One value of the permitted subset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// An integer in the CBOR range `[-2^64, 2^64 - 1]`.
    Int(i128),
    /// A CBOR byte string.
    Bytes(Vec<u8>),
    /// A CBOR text string.
    Text(String),
    /// A definite-length array.
    Array(Vec<Value>),
    /// A definite-length map, in encoded key order.
    ///
    /// Every key must be text, a byte string or an integer: [`decode`] refuses
    /// any other key type, and the infallible encoder assumes the invariant.
    Map(Vec<(Value, Value)>),
    /// A boolean.
    Bool(bool),
    /// `null`.
    Null,
}

impl Value {
    /// The text of a map entry, or `None` when the value is not a map.
    pub fn get(&self, key: &str) -> Option<&Value> {
        let Value::Map(entries) = self else {
            return None;
        };
        entries
            .iter()
            .find_map(|(entry_key, value)| match entry_key {
                Value::Text(name) if name == key => Some(value),
                _ => None,
            })
    }

    /// The entries of a map, or `None` when the value is not a map.
    pub fn entries(&self) -> Option<&[(Value, Value)]> {
        match self {
            Value::Map(entries) => Some(entries),
            _ => None,
        }
    }
}

/// A payload outside the permitted subset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// An indefinite-length string, array or map.
    Indefinite,
    /// A tag.
    Tag,
    /// A floating-point value.
    Float,
    /// A break.
    Break,
    /// A key that repeats.
    DuplicateKey,
    /// More than one item in the payload.
    TrailingBytes,
    /// A top-level value that is not a map.
    NotAMap,
    /// `undefined`, a simple value other than a boolean or `null`.
    Unsupported,
    /// A truncated or otherwise invalid item.
    Decode,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Error::Indefinite => "indefinite length is not permitted",
            Error::Tag => "a tag is not permitted",
            Error::Float => "a float is not permitted",
            Error::Break => "a break is not permitted",
            Error::DuplicateKey => "a map key repeats",
            Error::TrailingBytes => "bytes follow the first item",
            Error::NotAMap => "the payload is not a map",
            Error::Unsupported => "the item type is not permitted",
            Error::Decode => "the item is truncated or invalid",
        };
        f.write_str(message)
    }
}

impl std::error::Error for Error {}

/// Encode one value of the permitted subset.
pub fn encode(value: &Value) -> Vec<u8> {
    let mut encoder = Encoder::new(VecWriter(Vec::new()));
    encode_value(&mut encoder, value).expect("writing into a Vec cannot fail");
    encoder.into_writer().0
}

/// Decode exactly one map of the permitted subset.
pub fn decode(bytes: &[u8]) -> Result<Value, Error> {
    let mut decoder = Decoder::new(bytes);
    let value = decode_value(&mut decoder)?;
    if !matches!(value, Value::Map(_)) {
        return Err(Error::NotAMap);
    }
    if decoder.position() != bytes.len() {
        return Err(Error::TrailingBytes);
    }
    Ok(value)
}

fn encode_value(
    encoder: &mut Encoder<VecWriter>,
    value: &Value,
) -> Result<(), minicbor::encode::Error<std::convert::Infallible>> {
    match value {
        Value::Int(integer) => {
            encoder.i128(*integer)?;
        }
        Value::Bytes(bytes) => {
            encoder.bytes(bytes)?;
        }
        Value::Text(text) => {
            encoder.str(text)?;
        }
        Value::Array(items) => {
            encoder.array(items.len() as u64)?;
            for item in items {
                encode_value(encoder, item)?;
            }
        }
        Value::Map(entries) => {
            encoder.map(entries.len() as u64)?;
            for (key, item) in entries {
                encode_value(encoder, key)?;
                encode_value(encoder, item)?;
            }
        }
        Value::Bool(boolean) => {
            encoder.bool(*boolean)?;
        }
        Value::Null => {
            encoder.null()?;
        }
    }
    Ok(())
}

fn decode_value(decoder: &mut Decoder<'_>) -> Result<Value, Error> {
    let value = match decoded(decoder.datatype())? {
        Type::U8 | Type::U16 | Type::U32 | Type::U64 => {
            Value::Int(i128::from(decoded(decoder.u64())?))
        }
        Type::I8 | Type::I16 | Type::I32 | Type::I64 | Type::Int => {
            Value::Int(i128::from(decoded(decoder.int())?))
        }
        Type::Bytes => Value::Bytes(decoded(decoder.bytes())?.to_vec()),
        Type::String => Value::Text(decoded(decoder.str())?.to_string()),
        Type::Array => {
            let length = decoded(decoder.array())?.ok_or(Error::Indefinite)?;
            let mut items = Vec::new();
            for _ in 0..length {
                items.push(decode_value(decoder)?);
            }
            Value::Array(items)
        }
        Type::Map => {
            let length = decoded(decoder.map())?.ok_or(Error::Indefinite)?;
            let mut entries: Vec<(Value, Value)> = Vec::new();
            for _ in 0..length {
                let key = decode_value(decoder)?;
                if !matches!(key, Value::Text(_) | Value::Bytes(_) | Value::Int(_)) {
                    return Err(Error::Decode);
                }
                if entries.iter().any(|(seen, _)| seen == &key) {
                    return Err(Error::DuplicateKey);
                }
                let value = decode_value(decoder)?;
                entries.push((key, value));
            }
            Value::Map(entries)
        }
        Type::Bool => Value::Bool(decoded(decoder.bool())?),
        Type::Null => {
            decoded(decoder.null())?;
            Value::Null
        }
        Type::BytesIndef | Type::StringIndef | Type::ArrayIndef | Type::MapIndef => {
            return Err(Error::Indefinite)
        }
        Type::Tag => return Err(Error::Tag),
        Type::F16 | Type::F32 | Type::F64 => return Err(Error::Float),
        Type::Break => return Err(Error::Break),
        Type::Undefined | Type::Simple | Type::Unknown(_) => return Err(Error::Unsupported),
    };
    Ok(value)
}

fn decoded<T>(result: Result<T, minicbor::decode::Error>) -> Result<T, Error> {
    result.map_err(|_| Error::Decode)
}

#[cfg(test)]
mod tests {
    use super::{decode, encode, Error, Value};
    use crate::cobs;
    use crate::message::PingResult;

    fn fixture_payload(name: &str) -> Vec<u8> {
        let frame = std::fs::read(hand_test_support::fixtures::control_link_fixtures().join(name))
            .expect("fixture is readable");
        cobs::decode(&frame[1..frame.len() - 1]).expect("body is COBS")
    }

    #[test]
    fn permitted_types_round_trip() {
        let value = Value::Map(vec![
            (Value::Text("int".into()), Value::Int(-1)),
            (Value::Text("wide".into()), Value::Int(i128::from(u64::MAX))),
            (Value::Text("bytes".into()), Value::Bytes(vec![0, 1, 2])),
            (Value::Text("text".into()), Value::Text("hello".into())),
            (
                Value::Text("array".into()),
                Value::Array(vec![Value::Int(1), Value::Bool(false), Value::Null]),
            ),
            (Value::Text("true".into()), Value::Bool(true)),
        ]);

        assert_eq!(decode(&encode(&value)), Ok(value));
    }

    /// One row per banned form: each is refused with the class the specification
    /// names, so a caller never has to interpret a decoder's own vocabulary.
    #[test]
    fn a_refused_form_reports_its_own_class() {
        let array = encode(&Value::Array(vec![Value::Int(1)]));
        for (case, bytes, expected) in [
            (
                "an indefinite text string",
                vec![0x7f, 0x61, 0x61, 0xff],
                Error::Indefinite,
            ),
            ("an indefinite array", vec![0x9f, 0xff], Error::Indefinite),
            ("an indefinite map", vec![0xbf, 0xff], Error::Indefinite),
            ("a tag", vec![0xc0, 0x00], Error::Tag),
            ("a float", vec![0xfa, 0x00, 0x00, 0x00, 0x00], Error::Float),
            ("a break", vec![0xff], Error::Break),
            (
                "a repeated key",
                vec![0xa2, 0x61, 0x61, 0x01, 0x61, 0x61, 0x02],
                Error::DuplicateKey,
            ),
            ("a truncated item", vec![0xa1, 0x62, 0x69], Error::Decode),
            (
                "bytes after the first item",
                vec![0xa1, 0x01, 0x02, 0x00],
                Error::TrailingBytes,
            ),
            ("a non-map top level", array.clone(), Error::NotAMap),
            ("undefined", vec![0xf7], Error::Unsupported),
        ] {
            assert_eq!(decode(&bytes), Err(expected), "case {case}: the fault");
        }
    }

    /// Only the three label types the board matches may be a map key; any other
    /// key is the same malformed-frame class as a truncated item, and the label
    /// types still decode with their values.
    #[test]
    fn map_keys_must_be_text_a_byte_string_or_an_integer() {
        for (case, bytes) in [
            ("a null key", vec![0xa1, 0xf6, 0x01]),
            ("a true key", vec![0xa1, 0xf5, 0x01]),
            ("an empty-array key", vec![0xa1, 0x80, 0x01]),
            ("an empty-map key", vec![0xa1, 0xa0, 0x01]),
        ] {
            assert_eq!(
                decode(&bytes),
                Err(Error::Decode),
                "case {case}: a key of another type is a malformed frame"
            );
        }

        for (case, bytes, expected) in [
            (
                "a text key",
                vec![0xa1, 0x61, 0x61, 0x01],
                Value::Map(vec![(Value::Text("a".into()), Value::Int(1))]),
            ),
            (
                "an integer key",
                vec![0xa1, 0x01, 0x02],
                Value::Map(vec![(Value::Int(1), Value::Int(2))]),
            ),
            (
                "a byte-string key",
                vec![0xa1, 0x41, 0x61, 0x03],
                Value::Map(vec![(Value::Bytes(vec![0x61]), Value::Int(3))]),
            ),
        ] {
            assert_eq!(
                decode(&bytes),
                Ok(expected),
                "case {case}: a label-typed key decodes with its value"
            );
        }
    }

    /// A repeated key is refused before its value is decoded: the duplicate rule
    /// keeps its precedence even when the value it precedes is truncated.
    #[test]
    fn a_repeated_key_is_refused_before_its_truncated_value() {
        let bytes = [0xa2, 0x61, 0x61, 0x01, 0x61, 0x61, 0x62];
        assert_eq!(decode(&bytes), Err(Error::DuplicateKey));
    }

    #[test]
    fn pinned_error_payload_decodes() {
        let payload = fixture_payload("error.res.bin");
        let value = decode(&payload).expect("error response decodes");
        assert_eq!(value.get("id"), Some(&Value::Int(1)));
        let error = value.get("error").expect("error member");
        assert_eq!(
            error.get("kind"),
            Some(&Value::Text("invalid-params".into()))
        );
        assert_eq!(
            error.get("message"),
            Some(&Value::Text("params: expected a map".into()))
        );
    }

    #[test]
    fn pinned_pong_result_encodes_byte_for_byte() {
        let payload = fixture_payload("pong.res.bin");
        let value = decode(&payload).expect("pong response decodes");
        let result = value.get("result").expect("result member");
        let result = PingResult::decode(result).expect("ping result");

        // The envelope is `{"id": 1, "result": ...}`; its prefix is 12 bytes.
        assert_eq!(encode(&result.to_value()), payload[12..]);
    }
}

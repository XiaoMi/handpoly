#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright (C) 2026 Xiaomi Corporation

"""Reproduce the canonical control-link byte vectors.

Each vector is a whole frame: the ``0x00`` delimiter, the COBS-encoded CBOR
payload, and the closing ``0x00``. The payloads below are the only pinned
values; the bytes are composed here so a reader can check them by hand rather
than trusting a capture from a live board.

Usage (Python 3 standard library only):
    python3 scripts/generate-control-link-fixtures.py --write <dir>   # compose every .bin file into <dir>
    python3 scripts/generate-control-link-fixtures.py --check <dir>   # compare <dir>, print digests
"""

import argparse
import hashlib
import pathlib
import sys

FIXTURES = (
    pathlib.Path(__file__).resolve().parent.parent
    / "openspec" / "fixtures" / "control-link"
)

# Pinned request: no `params`, so the method runs with no arguments.
PING_REQUEST = {"id": 1, "method": "ping"}

# Pinned board.describe request: no `params`, so the method runs with no arguments.
DESCRIBE_REQUEST = {"id": 1, "method": "board.describe"}

# Pinned stream.open request: one `stream` number, the only member the method
# takes.
STREAM_OPEN_REQUEST = {"id": 2, "method": "stream.open", "params": {"stream": 0}}

# Keys follow the order the `stream.open` result requirement lists them in.
STREAM_OPEN_RESULT = {"transport": "uart", "frames": "bytes"}

# The coding members travel flat in the params map beside `stream`, and parity
# carries the product document's spelling, not the CDC code.
STREAM_CONFIGURE_REQUEST = {
    "id": 3,
    "method": "stream.configure",
    "params": {
        "stream": 0,
        "baud_rate": 115200,
        "data_bits": 8,
        "parity": "none",
        "stop_bits": 1,
    },
}

STREAM_CONFIGURE_RESPONSE = {"id": 3, "result": {}}

# A board-to-host stream.data frame: `method`, then `stream` and `data`, and no
# `id`.
STREAM_DATA = {"method": "stream.data", "stream": 0, "data": b"abc"}

# Keys follow the order the `ping` result requirement lists them in.
PONG_RESULT = {
    "protocol": 1,
    "firmware": "0.1.0+fixture",
    "hw_id": "DD8FF4B190955835",
    "uptime": 4296201863,
    "mp_runtime": {"heartbeat": 4242},
}

# Keys follow the order the `board.describe` requirements list them in: `board`
# then `channels` then `refused`; each declaration carries `channel`,
# `transport`, `endpoint`; the endpoint carries `type`, `device`, `interface`,
# then `vid` and `pid` for an `attached` device, then optional `serial`. The
# fixture board refused no carrier, so `refused` is an empty array, not an
# absent member.
DESCRIBE_RESULT = {
    "board": "hand_rp2354b",
    "channels": [
        {
            "channel": "serial:0",
            "transport": "uart",
            "endpoint": {
                "type": "usb",
                "device": "attached",
                "interface": 0,
                "vid": 6790,
                "pid": 21973,
            },
        },
        {
            "channel": "swd:0",
            "transport": "uart",
            "endpoint": {
                "type": "usb",
                "device": "board",
                "interface": 4,
            },
        },
    ],
    "refused": [],
}

# The answer to a `ping` whose `params` is text instead of a map.
ERROR_KIND = "invalid-params"
ERROR_MESSAGE = "params: expected a map"

# The file the transfer vectors address: 8000 bytes, so one block is 4096 bytes
# and the tail is 3904. The pattern is every byte value in turn, which puts
# plenty of `0x00` in the data, so both the COBS codes and the byte-string header
# are pinned by bytes rather than by a smooth run.
FILE_PATH = "/product/actions.py"
FILE_SIZE = 8000
FILE = (bytes(range(256)) * 32)[:FILE_SIZE]
PUT_BLOCK = FILE[:4096]
GET_TAIL = FILE[4096:]

# A second published file, so a listing pins an order as well as a shape.
ALIAS_PATH = "/product/alias"
ALIAS_SIZE = 120

# The answer to a `fs.remove` whose path has an empty segment.
PATH_INVALID_PATH = "/product//alias"
PATH_INVALID_MESSAGE = "path: /product//alias has an empty segment"


def cbor_head(major: int, value: int) -> bytes:
    """The shortest-form head for one major type and its argument."""
    if value < 24:
        return bytes([(major << 5) | value])
    if value < 0x100:
        return bytes([(major << 5) | 24, value])
    if value < 0x10000:
        return bytes([(major << 5) | 25]) + value.to_bytes(2, "big")
    if value < 0x100000000:
        return bytes([(major << 5) | 26]) + value.to_bytes(4, "big")
    return bytes([(major << 5) | 27]) + value.to_bytes(8, "big")


def cbor_encode(value) -> bytes:
    """One definite-length item of the control link's permitted subset.

    Maps keep their insertion order, which is the order the spec lists each
    message's fields in; integers take their shortest form. Nothing here can
    write the indefinite-length forms the spec bans.
    """
    if isinstance(value, bool):
        return b"\xf5" if value else b"\xf4"
    if isinstance(value, int):
        return cbor_head(0, value)
    if isinstance(value, bytes):
        return cbor_head(2, len(value)) + value
    if isinstance(value, str):
        raw = value.encode("utf-8")
        return cbor_head(3, len(raw)) + raw
    if isinstance(value, list):
        return cbor_head(4, len(value)) + b"".join(
            cbor_encode(item) for item in value
        )
    if isinstance(value, dict):
        out = cbor_head(5, len(value))
        for key, item in value.items():
            out += cbor_encode(key)
            out += cbor_encode(item)
        return out
    raise TypeError(f"unsupported pinned value type: {type(value).__name__}")


def encode_ping_request() -> bytes:
    return cbor_encode(PING_REQUEST)


def encode_pong_response() -> bytes:
    return cbor_encode({"id": 1, "result": PONG_RESULT})


def encode_describe_request() -> bytes:
    return cbor_encode(DESCRIBE_REQUEST)


def encode_describe_response() -> bytes:
    return cbor_encode({"id": 1, "result": DESCRIBE_RESULT})


def encode_stream_open_request() -> bytes:
    return cbor_encode(STREAM_OPEN_REQUEST)


def encode_stream_open_response() -> bytes:
    return cbor_encode({"id": 2, "result": STREAM_OPEN_RESULT})


def encode_stream_configure_request() -> bytes:
    return cbor_encode(STREAM_CONFIGURE_REQUEST)


def encode_stream_configure_response() -> bytes:
    return cbor_encode(STREAM_CONFIGURE_RESPONSE)


def encode_stream_data() -> bytes:
    return cbor_encode(STREAM_DATA)


def encode_error_response() -> bytes:
    return cbor_encode(
        {"id": 1, "error": {"kind": ERROR_KIND, "message": ERROR_MESSAGE}}
    )


def encode_put_request() -> bytes:
    """The first block of `FILE`: 4096 data bytes, the whole method's block."""
    assert len(PUT_BLOCK) == 4096
    return cbor_encode(
        {
            "id": 1,
            "method": "fs.put",
            "params": {
                "path": FILE_PATH,
                "size": FILE_SIZE,
                "offset": 0,
                "data": PUT_BLOCK,
            },
        }
    )


def encode_put_response() -> bytes:
    return cbor_encode({"id": 1, "result": {"next_offset": 4096, "complete": False}})


def encode_get_request() -> bytes:
    """The tail read the spec's `fs.get` scenarios describe."""
    return cbor_encode(
        {
            "id": 2,
            "method": "fs.get",
            "params": {"path": FILE_PATH, "offset": 4096, "len": 3904},
        }
    )


def encode_get_response() -> bytes:
    assert len(GET_TAIL) == 3904
    return cbor_encode(
        {
            "id": 2,
            "result": {"data": GET_TAIL, "size": FILE_SIZE, "next_offset": FILE_SIZE},
        }
    )


def encode_list_request() -> bytes:
    """No filter, so the request carries no `params` member."""
    return cbor_encode({"id": 3, "method": "fs.list"})


def encode_list_response() -> bytes:
    return cbor_encode(
        {
            "id": 3,
            "result": {
                "entries": [
                    {"path": FILE_PATH, "size": FILE_SIZE},
                    {"path": ALIAS_PATH, "size": ALIAS_SIZE},
                ]
            },
        }
    )


def encode_remove_request() -> bytes:
    return cbor_encode({"id": 4, "method": "fs.remove", "params": {"path": FILE_PATH}})


def encode_remove_response() -> bytes:
    return cbor_encode({"id": 4, "result": {}})


def encode_path_invalid_response() -> bytes:
    """The answer to `fs.remove` for a path with an empty segment."""
    return cbor_encode(
        {
            "id": 5,
            "error": {"kind": "path-invalid", "message": PATH_INVALID_MESSAGE},
        }
    )


def encode_invalid_indefinite() -> bytes:
    """The ping request with `method` as an indefinite-length text string.

    The encoder writes only definite lengths (the spec bans the indefinite
    form outright), so the banned header is spliced in around the encoded
    text: the result is the intended request, wire-invalid for exactly that
    reason. The assertion rebuilds the spliced payload from the pinned values
    with the method's value in indefinite form, so the splice stays honest if
    the pinned values ever change.
    """
    payload = encode_ping_request()
    definite_text = cbor_encode("ping")
    assert payload.endswith(definite_text), payload.hex()
    spliced = payload[: -len(definite_text)] + b"\x7f" + definite_text + b"\xff"
    assert spliced == (
        cbor_head(5, 2)
        + cbor_encode("id")
        + cbor_head(0, PING_REQUEST["id"])
        + cbor_encode("method")
        + b"\x7f"
        + definite_text
        + b"\xff"
    ), spliced.hex()
    return spliced


# name -> payload; the order is the order --check reports.
VECTORS = {
    "ping.req.bin": encode_ping_request,
    "pong.res.bin": encode_pong_response,
    "describe.req.bin": encode_describe_request,
    "describe.res.bin": encode_describe_response,
    "stream-open.req.bin": encode_stream_open_request,
    "stream-open.res.bin": encode_stream_open_response,
    "stream-configure.req.bin": encode_stream_configure_request,
    "stream-configure.res.bin": encode_stream_configure_response,
    "stream-data.bin": encode_stream_data,
    "error.res.bin": encode_error_response,
    "put.req.bin": encode_put_request,
    "put.res.bin": encode_put_response,
    "get.req.bin": encode_get_request,
    "get.res.bin": encode_get_response,
    "list.req.bin": encode_list_request,
    "list.res.bin": encode_list_response,
    "remove.req.bin": encode_remove_request,
    "remove.res.bin": encode_remove_response,
    "path-invalid.res.bin": encode_path_invalid_response,
    "invalid-indefinite.bin": encode_invalid_indefinite,
}


def cobs_encode(payload: bytes) -> bytes:
    """Consistent Overhead Byte Stuffing: no 0x00 survives in the output."""
    out = bytearray()
    block = bytearray()
    for byte in payload:
        if byte == 0:
            out.append(len(block) + 1)
            out.extend(block)
            block.clear()
        else:
            block.append(byte)
            if len(block) == 254:
                out.append(0xFF)
                out.extend(block)
                block.clear()
    out.append(len(block) + 1)
    out.extend(block)
    return bytes(out)


def frame(payload: bytes) -> bytes:
    return b"\x00" + cobs_encode(payload) + b"\x00"


def build() -> dict[str, bytes]:
    return {name: frame(make_payload()) for name, make_payload in VECTORS.items()}


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def write_all(output: pathlib.Path) -> int:
    output.mkdir(parents=True, exist_ok=True)
    for name, data in build().items():
        (output / name).write_bytes(data)
        print(f"wrote {name}  sha256 {digest(data)}")
    return 0


def check_all(directory: pathlib.Path) -> int:
    for name, expected in build().items():
        path = directory / name
        try:
            actual = path.read_bytes()
        except FileNotFoundError:
            print(f"missing {name}", file=sys.stderr)
            return 1
        if actual != expected:
            print(
                f"mismatch {name}: directory has sha256 {digest(actual)}, "
                f"pinned values give {digest(expected)}",
                file=sys.stderr,
            )
            return 1
        print(f"{name}  {digest(actual)}")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--write", metavar="DIR", help="write every vector into DIR")
    action.add_argument(
        "--check",
        metavar="DIR",
        help="compare DIR against the pinned values and print digests",
    )
    args = parser.parse_args(argv)
    directory = pathlib.Path(args.write or args.check)
    if args.write and directory.resolve() == FIXTURES:
        print(
            f"refusing to write into the fixture source directory {FIXTURES}",
            file=sys.stderr,
        )
        return 1
    return write_all(directory) if args.write else check_all(directory)


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright (C) 2026 Xiaomi Corporation

"""Reproduce the canonical product plugin package.

The package is the version 1 ``HPKG`` file described in
``openspec/specs/product-plugin/spec.md``: a 16-byte little-endian header, a
contiguous table of 12-byte ``{type, offset, length}`` entries, then the
sections, each 4-byte aligned and separated by zero bytes.

The manifest and script below are the only pinned values. The bytes are composed
here with ``struct.pack`` so a reader can check them by hand instead of trusting
a capture from a live board. The package carries the source bytes exactly as
written, trailing newlines and spacing included. The channel section (type 3) is
not pinned: it is derived from the manifest's ``carriers`` alone, with a minimal
CBOR encoder that follows the control link's permitted subset - shortest-form
integers, and the keys of each entry in the order ``channel``, ``peripheral``,
``tx``, ``rx``. That keeps the section a pure function of the manifest, which is
what lets a host rebuild a dumped package byte for byte.

Usage (Python 3 standard library only):
    python3 scripts/generate-plugin-package-fixtures.py --write <dir>   # compose plugin.pkg into <dir>
    python3 scripts/generate-plugin-package-fixtures.py --check <dir>   # compare <dir>/plugin.pkg, print its digest
"""

import argparse
import hashlib
import json
import pathlib
import struct
import sys

FIXTURES = (
    pathlib.Path(__file__).resolve().parent.parent
    / "openspec" / "fixtures" / "plugin-package"
)
PACKAGE_NAME = "plugin.pkg"

# The exact bytes of `plugin.json`. Its length leaves a two-byte gap before the
# aligned script section, so the vector pins real zero padding, and its one
# `board` carrier is the channel section the builder derives from it.
MANIFEST = (
    b"{\n"
    b'  "model": "lock",\n'
    b'  "script": "actions.py",\n'
    b'  "channels": [{"channel": "serial:0", "baud_rate": 921600}],\n'
    b'  "carriers": [{"channel": "serial:4", "device": "board", "peripheral": "uart", "tx": 4, "rx": 5}]\n'
    b"}\n"
)

# The exact bytes of `actions.py`. The import resolves on the host outside the
# plugin directory, so the document validates.
SCRIPT = (
    b"# Pinned product script.\n"
    b"from machine import Pin\n"
    b"\n"
    b"pin = Pin(0, Pin.OUT)\n"
    b'print("ready")\n'
)

MAGIC = b"HPKG"
VERSION = 1
HEADER_LEN = 16
ENTRY_SIZE = 12
MANIFEST_TYPE = 1
SCRIPT_TYPE = 2
CHANNELS_TYPE = 3


def align4(value: int) -> int:
    """Round ``value`` up to the next 4-byte boundary."""
    return (value + 3) & ~3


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


def cbor_text(value: str) -> bytes:
    """One UTF-8 text string (major type 3)."""
    raw = value.encode("utf-8")
    return cbor_head(3, len(raw)) + raw


def cbor_int(value: int) -> bytes:
    """One unsigned integer."""
    return cbor_head(0, value)


def cbor_map(entries: list) -> bytes:
    """One map from ordered ``(key, value)`` pairs."""
    out = cbor_head(5, len(entries))
    for key, value in entries:
        out += cbor_text(key)
        out += value
    return out


def cbor_array(items: list) -> bytes:
    """One array of already-encoded items."""
    out = cbor_head(4, len(items))
    return out + b"".join(items)


def channels_section(manifest: bytes = MANIFEST) -> bytes:
    """The channel section the manifest's ``board`` carriers build.

    The document is parsed once and its ``carriers`` entries with ``device``
    ``"board"`` are encoded in document order, each as a map whose keys appear
    in the order ``channel``, ``peripheral``, ``tx``, ``rx``. A document that
    declares no board carrier builds the empty array, so the section exists
    even then and the package always carries exactly three entries.
    """
    entries = []
    for carrier in json.loads(manifest).get("carriers", []):
        if carrier.get("device") != "board":
            continue
        entries.append(
            cbor_map(
                [
                    ("channel", cbor_text(carrier["channel"])),
                    ("peripheral", cbor_text(carrier["peripheral"])),
                    ("tx", cbor_int(carrier["tx"])),
                    ("rx", cbor_int(carrier["rx"])),
                ]
            )
        )
    return cbor_array(entries)


def build(manifest: bytes = MANIFEST, script: bytes = SCRIPT) -> bytes:
    """Compose the version 1 package from its three exact sections."""
    sections = [
        (MANIFEST_TYPE, manifest),
        (SCRIPT_TYPE, script),
        (CHANNELS_TYPE, channels_section(manifest)),
    ]
    header_len = HEADER_LEN + len(sections) * ENTRY_SIZE

    entries = []
    cursor = header_len
    for kind, data in sections:
        cursor = align4(cursor)
        entries.append((kind, cursor, len(data)))
        cursor += len(data)
    total_len = cursor

    package = bytearray(total_len)
    struct.pack_into(
        "<4sHHIHH",
        package,
        0,
        MAGIC,
        VERSION,
        header_len,
        total_len,
        len(sections),
        ENTRY_SIZE,
    )
    for index, (kind, offset, length) in enumerate(entries):
        struct.pack_into(
            "<III", package, HEADER_LEN + index * ENTRY_SIZE, kind, offset, length
        )
        package[offset : offset + length] = sections[index][1]
    return bytes(package)


def digest(data: bytes) -> str:
    """The SHA-256 of one package, as the check prints it."""
    return hashlib.sha256(data).hexdigest()


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument(
        "--write", metavar="DIR", help="write plugin.pkg into DIR, creating it"
    )
    action.add_argument(
        "--check",
        metavar="DIR",
        help="compare DIR's plugin.pkg with the pinned bytes and print its digest",
    )
    args = parser.parse_args(argv)
    directory = pathlib.Path(args.write or args.check)
    if args.write and directory.resolve() == FIXTURES:
        print(
            f"refusing to write into the fixture source directory {FIXTURES}",
            file=sys.stderr,
        )
        return 1

    expected = build()
    if args.write:
        directory.mkdir(parents=True, exist_ok=True)
        (directory / PACKAGE_NAME).write_bytes(expected)
        print(f"{PACKAGE_NAME}  {digest(expected)}")
        return 0

    try:
        actual = (directory / PACKAGE_NAME).read_bytes()
    except FileNotFoundError:
        print(f"missing {PACKAGE_NAME}", file=sys.stderr)
        return 1
    if actual != expected:
        print(
            f"{PACKAGE_NAME}: mismatch: directory holds {len(actual)} bytes"
            f" ({digest(actual)}), pinned values give {len(expected)} bytes ({digest(expected)})",
            file=sys.stderr,
        )
        return 1
    print(f"{PACKAGE_NAME}  {digest(expected)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

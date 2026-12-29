use std::fs;
use std::path::PathBuf;

use hand_daemon::plugin::Plugin;
use hand_daemon::plugin_package::{
    build_with_layout, inspect, CHANNELS_TYPE, ENTRY_SIZE, HEADER_LEN, MANIFEST_TYPE, SCRIPT_TYPE,
};

fn tree() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../openspec/fixtures/plugin-package/tree")
}

fn canonical_package() -> PathBuf {
    hand_test_support::fixtures::plugin_pkg().to_path_buf()
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Build from the checked-in tree and compare the whole package to the vector.
#[test]
fn the_builder_reproduces_the_canonical_package() {
    let tree = tree();
    let document = tree.join("plugin.json");
    let manifest = fs::read(&document)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", document.display()));
    let script = fs::read(tree.join("actions.py"))
        .unwrap_or_else(|error| panic!("cannot read the tree script: {error}"));
    let canonical = fs::read(canonical_package())
        .unwrap_or_else(|error| panic!("cannot read the canonical package: {error}"));

    let plugin = Plugin::load(&document).expect("the checked-in plugin validates");
    let (built, layout) = build_with_layout(&plugin).expect("a package");

    assert_eq!(
        built, canonical,
        "the builder and the package generator must produce the same bytes"
    );

    let read = inspect(&canonical).expect("the reader accepts the canonical package");
    assert_eq!(
        read, layout,
        "the reader and the builder must report one layout"
    );
    assert_eq!(read.total_bytes as usize, canonical.len());

    assert_eq!(&canonical[0..4], b"HPKG");
    assert_eq!(u16_at(&canonical, 4), 1);
    assert_eq!(u16_at(&canonical, 6), 52);
    assert_eq!(u16_at(&canonical, 12), 3);
    assert_eq!(u16_at(&canonical, 14), ENTRY_SIZE as u16);
    assert_eq!(u32_at(&canonical, 8) as usize, canonical.len());

    let (kind, offset, length) = (
        u32_at(&canonical, HEADER_LEN),
        u32_at(&canonical, HEADER_LEN + 4) as usize,
        u32_at(&canonical, HEADER_LEN + 8) as usize,
    );
    assert_eq!((kind, offset, length), (MANIFEST_TYPE, 52, manifest.len()));
    let second = HEADER_LEN + ENTRY_SIZE;
    let (kind, script_offset, script_length) = (
        u32_at(&canonical, second),
        u32_at(&canonical, second + 4) as usize,
        u32_at(&canonical, second + 8) as usize,
    );
    assert_eq!(
        (kind, script_offset, script_length),
        (SCRIPT_TYPE, 264, script.len())
    );
    let third = HEADER_LEN + 2 * ENTRY_SIZE;
    let (kind, channels_offset, channels_length) = (
        u32_at(&canonical, third),
        u32_at(&canonical, third + 4) as usize,
        u32_at(&canonical, third + 8) as usize,
    );
    assert_eq!(
        (kind, channels_offset, channels_length),
        (CHANNELS_TYPE, 352, 43)
    );
    assert_eq!(&canonical[52..52 + manifest.len()], manifest.as_slice());
    assert_eq!(
        &canonical[script_offset..script_offset + script.len()],
        script.as_slice()
    );

    const CHANNELS: [u8; 43] = [
        0x81, 0xa4, 0x67, b'c', b'h', b'a', b'n', b'n', b'e', b'l', 0x68, b's', b'e', b'r', b'i',
        b'a', b'l', b':', b'4', 0x6a, b'p', b'e', b'r', b'i', b'p', b'h', b'e', b'r', b'a', b'l',
        0x64, b'u', b'a', b'r', b't', 0x62, b't', b'x', 0x04, 0x62, b'r', b'x', 0x05,
    ];
    assert_eq!(
        &canonical[channels_offset..channels_offset + channels_length],
        CHANNELS.as_slice()
    );

    assert!(
        canonical[52 + manifest.len()..script_offset]
            .iter()
            .all(|&byte| byte == 0),
        "the two-byte gap before the script is zero"
    );
    assert!(
        canonical[script_offset + script.len()..channels_offset]
            .iter()
            .all(|&byte| byte == 0),
        "the one-byte gap before the channel section is zero"
    );
    assert_eq!(channels_offset + channels_length, canonical.len());
}

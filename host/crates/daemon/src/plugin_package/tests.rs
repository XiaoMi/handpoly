use std::fs;
use std::path::PathBuf;

use hand_contracts::ErrorKind;

use super::{
    align4, build, build_with_layout, gaps_are_zero, inspect, u16_at, u32_at, Layout, Section,
    CHANNELS_TYPE, ENTRY_SIZE, HEADER_LEN, MAGIC, MANIFEST_TYPE, SCRIPT_TYPE, VERSION,
};
use crate::plugin::Plugin;
use crate::test_support::case;

struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("hand-package-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a scratch directory");
        Self { path }
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let file = self.path.join(name);
        fs::write(&file, bytes).expect("a source file");
        file
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

const MANIFEST: &[u8] = concat!(
    "{\n",
    "  \"version\": \"0.1.0\",\n",
    "  \"model\": \"lock\",\n",
    "  \"script\": \"actions.py\",\n",
    "  \"channels\": [{\"channel\":\"serial:0\", \"baud_rate\": 921600}],\n",
    "  \"carriers\": [{\"channel\":\"serial:4\",\"device\":\"board\",\n",
    "  \"peripheral\":\"uart\",\"tx\":4,\"rx\":5}]\n",
    "}\n"
)
.as_bytes();

const SCRIPT: &[u8] =
    b"# Pinned script with a trailing newline.\nfrom machine import Pin\n\npin = Pin(0, Pin.OUT)\n";

const CHANNELS: &[u8] = &[
    0x81, 0xa4, 0x67, b'c', b'h', b'a', b'n', b'n', b'e', b'l', 0x68, b's', b'e', b'r', b'i', b'a',
    b'l', b':', b'4', 0x6a, b'p', b'e', b'r', b'i', b'p', b'h', b'e', b'r', b'a', b'l', 0x64, b'u',
    b'a', b'r', b't', 0x62, b't', b'x', 0x04, 0x62, b'r', b'x', 0x05,
];

fn plugin(name: &str) -> (Scratch, Plugin) {
    let scratch = Scratch::new(name);
    let document = scratch.write("plugin.json", MANIFEST);
    scratch.write("actions.py", SCRIPT);
    let plugin = Plugin::load(&document).expect("the pinned plugin validates");
    (scratch, plugin)
}

fn entry(bytes: &[u8], index: usize) -> (u32, u32, u32) {
    let at = HEADER_LEN + index * ENTRY_SIZE;
    (
        u32_at(bytes, at),
        u32_at(bytes, at + 4),
        u32_at(bytes, at + 8),
    )
}

fn payload<'a>(bytes: &'a [u8], layout: &Layout, kind: u32) -> &'a [u8] {
    let section = layout
        .sections
        .iter()
        .find(|section| section.kind == kind)
        .unwrap_or_else(|| panic!("a section of type {kind}"));
    let start = section.offset as usize;
    &bytes[start..start + section.length as usize]
}

fn mutate(bytes: &[u8], change: impl FnOnce(&mut [u8])) -> Vec<u8> {
    let mut copy = bytes.to_vec();
    change(&mut copy);
    copy
}

fn compose(sections: &[(u32, &[u8])]) -> Vec<u8> {
    let header_len = HEADER_LEN + sections.len() * super::ENTRY_SIZE;
    let mut cursor = header_len;
    let mut entries = Vec::with_capacity(sections.len());
    for (kind, data) in sections {
        cursor = align4(cursor).expect("an aligned offset");
        entries.push((*kind, cursor as u32, data.len() as u32));
        cursor += data.len();
    }
    let mut package = vec![0_u8; cursor];
    package[0..4].copy_from_slice(&MAGIC);
    package[4..6].copy_from_slice(&VERSION.to_le_bytes());
    package[6..8].copy_from_slice(&(header_len as u16).to_le_bytes());
    package[8..12].copy_from_slice(&(cursor as u32).to_le_bytes());
    package[12..14].copy_from_slice(&(sections.len() as u16).to_le_bytes());
    package[14..16].copy_from_slice(&(super::ENTRY_SIZE as u16).to_le_bytes());
    for (index, (kind, offset, length)) in entries.iter().enumerate() {
        let at = HEADER_LEN + index * super::ENTRY_SIZE;
        super::write_entry(
            &mut package[at..at + super::ENTRY_SIZE],
            *kind,
            *offset,
            *length,
        );
        let start = *offset as usize;
        package[start..start + sections[index].1.len()].copy_from_slice(sections[index].1);
    }
    package
}

/// The header fields, both section lengths, every zero gap and the raw source
/// bytes are exact, and the reader describes the builder's bytes identically
/// so two implementations cannot report different offsets.
#[test]
fn the_builder_writes_the_pinned_layout() {
    let (scratch, plugin) = plugin("header");
    let package = build(&plugin).expect("a package");
    let manifest = fs::read(scratch.path.join("plugin.json")).expect("the document");
    let script = fs::read(scratch.path.join("actions.py")).expect("the script");

    case("header, table and padding", || {
        assert_eq!(&package[0..4], &MAGIC);
        assert_eq!(u16_at(&package, 4), VERSION);
        assert_eq!(u16_at(&package, 6), 52, "header_len is 16 + 3 * 12");
        assert_eq!(u32_at(&package, 8), package.len() as u32);
        assert_eq!(u16_at(&package, 12), 3);
        assert_eq!(u16_at(&package, 14), 12);

        let (kind, offset, length) = entry(&package, 0);
        assert_eq!(
            (kind, offset, length as usize),
            (MANIFEST_TYPE, 52, manifest.len())
        );
        let (kind, offset, length) = entry(&package, 1);
        let script_offset = align4(52 + manifest.len()).expect("an aligned offset");
        assert_eq!(
            (kind, offset as usize, length as usize),
            (SCRIPT_TYPE, script_offset, script.len())
        );
        let (kind, offset, length) = entry(&package, 2);
        let channels_offset = align4(script_offset + script.len()).expect("an aligned offset");
        assert_eq!(
            (kind, offset as usize, length as usize),
            (CHANNELS_TYPE, channels_offset, CHANNELS.len())
        );

        assert_eq!(&package[52..52 + manifest.len()], manifest);
        assert_eq!(
            &package[script_offset..script_offset + script.len()],
            script
        );
        assert_eq!(
            &package[channels_offset..channels_offset + CHANNELS.len()],
            CHANNELS
        );
        assert!(
            gaps_are_zero(&package, 52 + manifest.len(), script_offset),
            "the gap between the sections is zero"
        );
        assert!(
            gaps_are_zero(&package, script_offset + script.len(), channels_offset),
            "the gap between the script and the channel section is zero"
        );
        assert_eq!(u16_at(&package, 6), 52, "the table ends at header_len");
    });

    case("sections carry the raw source bytes", || {
        let layout = inspect(&package).expect("the builder's bytes are a package");
        assert_eq!(payload(&package, &layout, MANIFEST_TYPE), manifest);
        assert_eq!(payload(&package, &layout, SCRIPT_TYPE), script);
        assert_eq!(payload(&package, &layout, CHANNELS_TYPE), CHANNELS);

        let parsed: serde_json::Value =
            serde_json::from_slice(&manifest).expect("the document parses");
        assert_ne!(
            manifest,
            serde_json::to_vec(&parsed).expect("a normalized document"),
            "the test source must not already be normalized"
        );
        assert!(SCRIPT.ends_with(b"\n"));
    });

    case("the reader agrees with the builder", || {
        let (package, built) = build_with_layout(&plugin).expect("a package");
        let read = inspect(&package).expect("the builder's bytes are a package");
        assert_eq!(read, built);
        assert_eq!(read.total_bytes as usize, package.len());
    });
}

/// A script outside the document's directory loads and the package carries
/// that file's exact bytes, and the same plugin builds the same bytes every
/// time, including after a reload.
#[test]
fn the_builder_carries_a_shared_script_and_is_deterministic() {
    case("a script outside the document", || {
        let scratch = Scratch::new("shared-script");
        fs::create_dir_all(scratch.path.join("shared")).expect("a shared directory");
        fs::create_dir_all(scratch.path.join("products")).expect("a plugin directory");
        let shared = scratch.write("shared/actions.py", SCRIPT);
        let document = scratch.write(
            "products/plugin.json",
            br#"{"model":"lock","script":"../shared/actions.py"}"#,
        );

        let plugin = Plugin::load(&document).expect("a shared script validates");
        assert_eq!(
            fs::canonicalize(plugin.script()).expect("the resolved script"),
            fs::canonicalize(&shared).expect("the shared script")
        );

        let (package, layout) = build_with_layout(&plugin).expect("a package");
        assert_eq!(layout.total_bytes as usize, package.len());
        let (kind, offset, length) = entry(&package, 1);
        assert_eq!(kind, SCRIPT_TYPE);
        assert_eq!(layout.sections[1].kind, SCRIPT_TYPE);
        assert_eq!(
            (offset, length),
            (layout.sections[1].offset, layout.sections[1].length)
        );
        assert_eq!(&package[offset as usize..][..length as usize], SCRIPT);
    });

    case("the same plugin builds the same bytes", || {
        let (scratch, plugin) = plugin("deterministic");
        let first = build(&plugin).expect("a package");
        let second = build(&plugin).expect("a second package");
        assert_eq!(first, second);

        let reloaded = Plugin::load(&scratch.path.join("plugin.json")).expect("a reload");
        assert_eq!(build(&reloaded).expect("a third package"), first);
    });
}

/// The reader names every rule it enforces, keeps a type this version does not
/// know, and refuses a package shorter than its fixed header before reading
/// any field.
#[test]
fn the_reader_refuses_broken_layouts_and_reports_unknown_sections() {
    let (scratch, plugin) = plugin("negative");
    let good = build(&plugin).expect("a package");
    let manifest = fs::read(scratch.path.join("plugin.json")).expect("the document");
    let script = fs::read(scratch.path.join("actions.py")).expect("the script");
    let manifest_end = 52 + manifest.len();
    let script_offset = align4(manifest_end).expect("an aligned offset");
    let _ = align4(script_offset + script.len()).expect("an aligned offset");
    assert!(
        manifest_end < script_offset,
        "the pinned document must leave a real padding gap"
    );

    case("every broken layout is rejected by its own rule", || {
        let cases: Vec<(&str, &str, Vec<u8>)> = vec![
            (
                "wrong magic",
                "magic",
                mutate(&good, |bytes| bytes[0] = b'X'),
            ),
            (
                "unsupported version",
                "unsupported version",
                mutate(&good, |bytes| {
                    bytes[4..6].copy_from_slice(&2_u16.to_le_bytes());
                }),
            ),
            (
                "reserved type",
                "reserved section type 0",
                mutate(&good, |bytes| {
                    bytes[16..20].copy_from_slice(&0_u32.to_le_bytes());
                }),
            ),
            (
                "duplicate section",
                "appears 2 times",
                mutate(&good, |bytes| {
                    bytes[28..32].copy_from_slice(&MANIFEST_TYPE.to_le_bytes());
                }),
            ),
            (
                "missing section",
                "appears 0 times",
                mutate(&good, |bytes| {
                    bytes[40..44].copy_from_slice(&4_u32.to_le_bytes());
                }),
            ),
            (
                "header_len disagrees with entry_count",
                "header_len is not 16 + entry_count * 12",
                mutate(&good, |bytes| {
                    bytes[6..8].copy_from_slice(&56_u16.to_le_bytes());
                }),
            ),
            (
                "offset below header_len",
                "below header_len",
                mutate(&good, |bytes| {
                    bytes[20..24].copy_from_slice(&16_u32.to_le_bytes());
                }),
            ),
            (
                "unaligned offset",
                "not 4-byte aligned",
                mutate(&good, |bytes| {
                    bytes[32..36].copy_from_slice(&(script_offset as u32 + 1).to_le_bytes());
                }),
            ),
            (
                "overlapping sections",
                "overlap",
                mutate(&good, |bytes| {
                    bytes[32..36].copy_from_slice(&52_u32.to_le_bytes());
                }),
            ),
            (
                "non-zero section padding",
                "padding between sections",
                mutate(&good, |bytes| {
                    bytes[manifest_end] = 1;
                }),
            ),
            (
                "unsorted entries",
                "strictly ascending",
                mutate(&good, |bytes| {
                    bytes[16..20].copy_from_slice(&CHANNELS_TYPE.to_le_bytes());
                    bytes[40..44].copy_from_slice(&MANIFEST_TYPE.to_le_bytes());
                }),
            ),
            (
                "wrong entry_size",
                "entry_size",
                mutate(&good, |bytes| {
                    bytes[14..16].copy_from_slice(&16_u16.to_le_bytes());
                }),
            ),
            ("trailing bytes", "file length", {
                let mut bytes = good.clone();
                bytes.push(0);
                bytes
            }),
            (
                "last section ends before total_len",
                "does not end at total_len",
                mutate(&good, |bytes| {
                    bytes[48..52].copy_from_slice(&(CHANNELS.len() as u32 - 1).to_le_bytes());
                }),
            ),
        ];

        for (name, expected, bytes) in cases {
            let error = inspect(&bytes).expect_err(&format!("{name} must be refused"));
            let text = error.to_string();
            assert!(
                text.contains(expected),
                "{name}: rejected by its own rule, expected `{expected}`, got `{text}`"
            );
        }

        let layout = inspect(&good).expect("the unmutated package is valid");
        assert_eq!(layout.total_bytes as usize, good.len());
        assert_eq!(payload(&good, &layout, MANIFEST_TYPE), manifest);
        assert_eq!(payload(&good, &layout, SCRIPT_TYPE), script);
        assert_eq!(payload(&good, &layout, CHANNELS_TYPE), CHANNELS);
    });

    case("a package shorter than the header", || {
        let error = inspect(&MAGIC).expect_err("four bytes are not a header");
        assert!(
            error.to_string().contains("shorter than the fixed header"),
            "{error}"
        );
    });

    case("an unknown section type is kept", || {
        let package = compose(&[
            (MANIFEST_TYPE, &manifest),
            (SCRIPT_TYPE, &script),
            (CHANNELS_TYPE, CHANNELS),
            (4, b"\xde\xad\xbe\xef"),
        ]);
        let layout = inspect(&package).expect("an unknown type does not invalidate the package");
        assert_eq!(payload(&package, &layout, MANIFEST_TYPE), manifest);
        assert_eq!(payload(&package, &layout, SCRIPT_TYPE), script);
        assert_eq!(payload(&package, &layout, CHANNELS_TYPE), CHANNELS);
        let (kind, offset, length) = entry(&package, 3);
        assert_eq!((kind, length as usize), (4, 4));
        assert_eq!(
            layout.sections[3],
            Section {
                kind: 4,
                offset,
                length,
            },
            "a type this version does not name is reported, not dropped"
        );
    });

    case("an unknown section type has no name", || {
        let section = Section {
            kind: 4,
            offset: 0,
            length: 0,
        };
        assert_eq!(section.name(), None);
        assert_eq!(
            Section {
                kind: MANIFEST_TYPE,
                offset: 52,
                length: 110
            }
            .name(),
            Some("manifest")
        );
        assert_eq!(
            Section {
                kind: SCRIPT_TYPE,
                offset: 168,
                length: 87
            }
            .name(),
            Some("script")
        );
        assert_eq!(
            Section {
                kind: CHANNELS_TYPE,
                offset: 260,
                length: 42
            }
            .name(),
            Some("channels")
        );
    });
}

/// The channel section is the document's `board` carriers alone: an attached
/// carrier is not encoded, and a document that declares none builds the empty
/// CBOR array.
#[test]
fn the_channel_section_carries_the_board_carriers() {
    case("an attached carrier is not encoded", || {
        let scratch = Scratch::new("channels-attached-only");
        let document = scratch.write(
            "plugin.json",
            concat!(
                r#"{"model":"lock","script":"actions.py","channels":[],"#,
                r#""carriers":[{"channel":"serial:1","device":"attached","#,
                r#""vid":41802,"pid":54321,"interface":2}]}"#
            )
            .as_bytes(),
        );
        scratch.write("actions.py", b"import time\n");
        let plugin = Plugin::load(&document).expect("the attached carrier validates");
        let (package, layout) = build_with_layout(&plugin).expect("a package");
        assert_eq!(payload(&package, &layout, CHANNELS_TYPE), &[0x80]);
    });

    case("no carriers builds the empty array", || {
        let scratch = Scratch::new("channels-empty");
        let document = scratch.write(
            "plugin.json",
            r#"{"model":"lock","script":"actions.py"}"#.as_bytes(),
        );
        scratch.write("actions.py", b"import time\n");
        let plugin = Plugin::load(&document).expect("the document validates");
        let (package, layout) = build_with_layout(&plugin).expect("a package");
        assert_eq!(layout.sections.len(), 3);
        assert_eq!(payload(&package, &layout, CHANNELS_TYPE), &[0x80]);
    });

    case("the section is derived from the manifest alone", || {
        let (scratch, plugin) = plugin("channels-rebuild");
        let (package, _) = build_with_layout(&plugin).expect("a package");
        let layout = inspect(&package).expect("the package reads");
        let manifest_section = payload(&package, &layout, MANIFEST_TYPE);
        let rebuilt_manifest = scratch.path.join("rebuild");
        std::fs::create_dir_all(&rebuilt_manifest).expect("a dump directory");
        std::fs::write(rebuilt_manifest.join("plugin.json"), manifest_section)
            .expect("the document is dumped");
        std::fs::write(
            rebuilt_manifest.join("actions.py"),
            payload(&package, &layout, SCRIPT_TYPE),
        )
        .expect("the script is dumped");
        let reloaded = Plugin::load(&rebuilt_manifest.join("plugin.json")).expect("a reload");
        assert_eq!(build(&reloaded).expect("the dump rebuilds"), package);
    });
}

/// A source file the document names but that is gone fails the build as
/// configuration, naming the source.
#[test]
fn a_missing_source_is_config_invalid() {
    let (scratch, plugin) = plugin("missing-source");
    fs::remove_file(scratch.path.join("actions.py")).expect("the script is removed");
    let error = build(&plugin).expect_err("a missing source fails the build");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("actions.py"),
        "the failure names the source: {error}"
    );
}

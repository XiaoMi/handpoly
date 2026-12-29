use std::fs;
use std::path::Path;

use crate::discovery::DiscoveryError;
use crate::plugin::{CarrierDevice, CarrierEntry, Plugin};

pub const MAGIC: [u8; 4] = *b"HPKG";

pub const VERSION: u16 = 1;

pub const HEADER_LEN: usize = 16;

pub const ENTRY_SIZE: usize = 12;

pub const MANIFEST_TYPE: u32 = 1;

pub const SCRIPT_TYPE: u32 = 2;

pub const CHANNELS_TYPE: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Section {
    pub kind: u32,
    pub offset: u32,
    pub length: u32,
}

impl Section {
    #[must_use]
    pub const fn name(&self) -> Option<&'static str> {
        match self.kind {
            MANIFEST_TYPE => Some("manifest"),
            SCRIPT_TYPE => Some("script"),
            CHANNELS_TYPE => Some("channels"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub total_bytes: u32,
    pub sections: Vec<Section>,
}

pub fn build(plugin: &Plugin) -> Result<Vec<u8>, DiscoveryError> {
    build_with_layout(plugin).map(|(package, _)| package)
}

pub fn build_with_layout(plugin: &Plugin) -> Result<(Vec<u8>, Layout), DiscoveryError> {
    let manifest = read_source(plugin.document(), "document")?;
    let script = read_source(plugin.script(), "script")?;
    let channels = channels_section(plugin.carriers());
    let sections = [
        (MANIFEST_TYPE, manifest.as_slice()),
        (SCRIPT_TYPE, script.as_slice()),
        (CHANNELS_TYPE, channels.as_slice()),
    ];

    let entry_count = u16::try_from(sections.len()).map_err(|_| too_large())?;
    let header_len = HEADER_LEN + usize::from(entry_count) * ENTRY_SIZE;
    let header_len = u16::try_from(header_len).map_err(|_| too_large())?;

    let mut placed = Vec::with_capacity(sections.len());
    let mut cursor = usize::from(header_len);
    for (kind, data) in &sections {
        cursor = align4(cursor)?;
        placed.push(Section {
            kind: *kind,
            offset: u32::try_from(cursor).map_err(|_| too_large())?,
            length: u32::try_from(data.len()).map_err(|_| too_large())?,
        });
        cursor = cursor.checked_add(data.len()).ok_or_else(too_large)?;
    }
    let total_len = u32::try_from(cursor).map_err(|_| too_large())?;
    let layout = Layout {
        total_bytes: total_len,
        sections: placed,
    };

    let mut package = vec![0_u8; cursor];
    package[0..4].copy_from_slice(&MAGIC);
    package[4..6].copy_from_slice(&VERSION.to_le_bytes());
    package[6..8].copy_from_slice(&header_len.to_le_bytes());
    package[8..12].copy_from_slice(&total_len.to_le_bytes());
    package[12..14].copy_from_slice(&entry_count.to_le_bytes());
    package[14..16].copy_from_slice(&(ENTRY_SIZE as u16).to_le_bytes());

    for (index, ((_, data), section)) in sections.iter().zip(&layout.sections).enumerate() {
        let at = HEADER_LEN + index * ENTRY_SIZE;
        write_entry(
            &mut package[at..at + ENTRY_SIZE],
            section.kind,
            section.offset,
            section.length,
        );
        let start = section.offset as usize;
        package[start..start + data.len()].copy_from_slice(data);
    }
    Ok((package, layout))
}

fn read_source(path: &Path, role: &str) -> Result<Vec<u8>, DiscoveryError> {
    fs::read(path).map_err(|error| {
        DiscoveryError::config_invalid(format!(
            "cannot read the plugin {role} {} for the package: {error}",
            crate::paths::readable(path)
        ))
    })
}

fn channels_section(carriers: &[CarrierEntry]) -> Vec<u8> {
    use hand_control_link::cbor::{self, Value as Cbor};

    let entries = carriers
        .iter()
        .filter_map(|carrier| match &carrier.device {
            CarrierDevice::Board { peripheral, tx, rx } => Some(Cbor::Map(vec![
                (
                    Cbor::Text("channel".to_owned()),
                    Cbor::Text(carrier.channel.clone()),
                ),
                (
                    Cbor::Text("peripheral".to_owned()),
                    Cbor::Text(peripheral.as_str().to_owned()),
                ),
                (Cbor::Text("tx".to_owned()), Cbor::Int(i128::from(*tx))),
                (Cbor::Text("rx".to_owned()), Cbor::Int(i128::from(*rx))),
            ])),
            CarrierDevice::Attached { .. } => None,
        })
        .collect();
    cbor::encode(&Cbor::Array(entries))
}

fn align4(value: usize) -> Result<usize, DiscoveryError> {
    value
        .checked_add(3)
        .map(|padded| padded & !3)
        .ok_or_else(too_large)
}

fn too_large() -> DiscoveryError {
    DiscoveryError::config_invalid(
        "the plugin package does not fit a version 1 header: sections and offsets are 32-bit \
         and the header is 16-bit",
    )
}

fn write_entry(entry: &mut [u8], kind: u32, offset: u32, length: u32) {
    entry[0..4].copy_from_slice(&kind.to_le_bytes());
    entry[4..8].copy_from_slice(&offset.to_le_bytes());
    entry[8..12].copy_from_slice(&length.to_le_bytes());
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageError {
    pub message: String,
}

impl PackageError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for PackageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for PackageError {}

pub fn inspect(bytes: &[u8]) -> Result<Layout, PackageError> {
    if bytes.len() < HEADER_LEN {
        return Err(PackageError::new("shorter than the fixed header"));
    }
    if bytes[0..4] != MAGIC {
        return Err(PackageError::new("wrong magic"));
    }
    let version = u16_at(bytes, 4);
    if version != VERSION {
        return Err(PackageError::new(format!("unsupported version {version}")));
    }
    let header_len = usize::from(u16_at(bytes, 6));
    let total_len = u32_at(bytes, 8);
    let entry_count = usize::from(u16_at(bytes, 12));
    let entry_size = usize::from(u16_at(bytes, 14));
    if entry_size != ENTRY_SIZE {
        return Err(PackageError::new(format!(
            "entry_size {entry_size} is not {ENTRY_SIZE}"
        )));
    }
    let file_len = u32::try_from(bytes.len())
        .map_err(|_| PackageError::new("the file is longer than a 32-bit total_len can name"))?;
    if total_len != file_len {
        return Err(PackageError::new(
            "total_len does not equal the file length",
        ));
    }
    let table_end = HEADER_LEN + entry_count * ENTRY_SIZE;
    if header_len < table_end {
        return Err(PackageError::new("header_len precedes the entry table"));
    }
    if header_len > bytes.len() {
        return Err(PackageError::new("header_len passes the file"));
    }
    if header_len != table_end {
        return Err(PackageError::new("header_len is not 16 + entry_count * 12"));
    }

    let mut entries = Vec::with_capacity(entry_count);
    for index in 0..entry_count {
        let at = HEADER_LEN + index * ENTRY_SIZE;
        entries.push((
            u32_at(bytes, at),
            u32_at(bytes, at + 4),
            u32_at(bytes, at + 8),
        ));
    }
    if entries.iter().any(|(kind, _, _)| *kind == 0) {
        return Err(PackageError::new("reserved section type 0"));
    }
    for required in [MANIFEST_TYPE, SCRIPT_TYPE, CHANNELS_TYPE] {
        let count = entries
            .iter()
            .filter(|(kind, _, _)| *kind == required)
            .count();
        if count != 1 {
            return Err(PackageError::new(format!(
                "section type {required} appears {count} times"
            )));
        }
    }

    let mut sections = Vec::with_capacity(entry_count);
    let header_len_u32 = header_len as u32;
    let mut previous_type: Option<u32> = None;
    let mut previous_end = header_len_u32;
    for (kind, offset, length) in entries {
        if previous_type.is_some_and(|previous| kind <= previous) {
            return Err(PackageError::new(
                "entries are not strictly ascending by type",
            ));
        }
        if offset < header_len_u32 {
            return Err(PackageError::new("section offset below header_len"));
        }
        if !offset.is_multiple_of(4) {
            return Err(PackageError::new("section offset is not 4-byte aligned"));
        }
        if offset < previous_end {
            return Err(PackageError::new("sections overlap or are reordered"));
        }
        let end = offset
            .checked_add(length)
            .ok_or_else(|| PackageError::new("a section length overflows the file"))?;
        if end > total_len {
            return Err(PackageError::new("a section passes total_len"));
        }
        let gap_start = previous_end as usize;
        let gap_end = offset as usize;
        if !gaps_are_zero(bytes, gap_start, gap_end) {
            return Err(PackageError::new("non-zero padding between sections"));
        }
        sections.push(Section {
            kind,
            offset,
            length,
        });
        previous_type = Some(kind);
        previous_end = end;
    }
    if previous_end != total_len {
        return Err(PackageError::new(
            "the last section does not end at total_len",
        ));
    }
    Ok(Layout {
        total_bytes: total_len,
        sections,
    })
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn gaps_are_zero(bytes: &[u8], from: usize, to: usize) -> bool {
    bytes[from..to].iter().all(|&byte| byte == 0)
}

#[cfg(test)]
mod tests;

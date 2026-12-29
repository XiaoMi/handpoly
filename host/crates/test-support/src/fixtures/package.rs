/// Compose a version 1 package from arbitrary sections.
pub fn package(sections: &[(u32, &[u8])]) -> Vec<u8> {
    use hand_daemon::plugin_package::{ENTRY_SIZE, HEADER_LEN, MAGIC, VERSION};
    let header_len = HEADER_LEN + sections.len() * ENTRY_SIZE;
    let mut cursor = header_len;
    let mut entries = Vec::with_capacity(sections.len());
    for (kind, data) in sections {
        cursor = (cursor + 3) & !3;
        entries.push((*kind, cursor as u32, data.len() as u32));
        cursor += data.len();
    }
    let mut package = vec![0_u8; cursor];
    package[0..4].copy_from_slice(&MAGIC);
    package[4..6].copy_from_slice(&VERSION.to_le_bytes());
    package[6..8].copy_from_slice(&(header_len as u16).to_le_bytes());
    package[8..12].copy_from_slice(&(cursor as u32).to_le_bytes());
    package[12..14].copy_from_slice(&(sections.len() as u16).to_le_bytes());
    package[14..16].copy_from_slice(&(ENTRY_SIZE as u16).to_le_bytes());
    for (index, (kind, offset, length)) in entries.iter().enumerate() {
        let at = HEADER_LEN + index * ENTRY_SIZE;
        package[at..at + 4].copy_from_slice(&kind.to_le_bytes());
        package[at + 4..at + 8].copy_from_slice(&offset.to_le_bytes());
        package[at + 8..at + 12].copy_from_slice(&length.to_le_bytes());
        let start = *offset as usize;
        package[start..start + sections[index].1.len()].copy_from_slice(sections[index].1);
    }
    package
}

//! The record format of a segment file: `[length: u32 LE][CRC-32: u32 LE][bytes]`.

pub(super) const HEADER_BYTES: usize = 8;

/// The bytes of one record in a segment file.
pub(super) fn frame_size(bytes: &[u8]) -> u64 {
    (HEADER_BYTES + bytes.len()) as u64
}

/// The project id in the meta line of a record (`worker::Meta`).
pub(super) fn record_project(bytes: &[u8]) -> Option<i64> {
    #[derive(serde::Deserialize)]
    struct ProjectId {
        project_id: i64,
    }
    let line = bytes.split(|b| *b == b'\n').next()?;
    serde_json::from_slice::<ProjectId>(line)
        .ok()
        .map(|meta| meta.project_id)
}

/// Encodes one record.
pub(super) fn frame(buffer: &mut Vec<u8>, bytes: &[u8]) {
    let length = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    buffer.extend_from_slice(&length.to_le_bytes());
    buffer.extend_from_slice(&crc32fast::hash(bytes).to_le_bytes());
    buffer.extend_from_slice(bytes);
}

/// The complete and valid records at the start of a buffer, with the offset
/// after each one. `start` is the file offset of the buffer. It stops after `max` records, so a
/// read of 8 MiB checks and copies only the records that the worker takes.
pub(super) fn parse_frames(buffer: &[u8], start: u64, max: usize) -> Vec<(u64, &[u8])> {
    let mut records = Vec::new();
    let mut at = 0;
    while records.len() < max
        && let Some((header, _)) = buffer[at..].split_first_chunk::<HEADER_BYTES>()
    {
        let [l0, l1, l2, l3, c0, c1, c2, c3] = *header;
        let length = u32::from_le_bytes([l0, l1, l2, l3]) as usize;
        let crc = u32::from_le_bytes([c0, c1, c2, c3]);
        let end = at + HEADER_BYTES + length;
        if end > buffer.len() {
            break;
        }
        let bytes = &buffer[at + HEADER_BYTES..end];
        if crc32fast::hash(bytes) != crc {
            break;
        }
        records.push((start + end as u64, bytes));
        at = end;
    }
    records
}

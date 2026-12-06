//! Pure binary snapshot codec shared by context storage and its fuzz target.

use std::fmt::Write as _;

pub(crate) const MAGIC: &[u8; 4] = b"RVCT";
pub(crate) const VERSION: u16 = 1;
pub(crate) const FRAME_HEADER_BYTES: usize = 26;
pub(crate) const MAX_SEGMENT_BYTES: u64 = 1024 * 1024;
pub(crate) const MAX_CONTEXT_RECORDS: usize = 128;
pub(crate) const MAX_CONTEXT_TEXT_BYTES: usize = 32 * 1024;

#[repr(u8)]
#[derive(Clone, Copy)]
enum ContextKind {
    Goal = 1,
    Responsibility = 2,
    Constraint = 3,
    Decision = 4,
    Finding = 5,
    Todo = 6,
}

impl ContextKind {
    fn from_code(code: &str) -> Option<Self> {
        match code {
            "G" => Some(Self::Goal),
            "R" => Some(Self::Responsibility),
            "C" => Some(Self::Constraint),
            "D" => Some(Self::Decision),
            "F" => Some(Self::Finding),
            "T" => Some(Self::Todo),
            _ => None,
        }
    }

    fn code(byte: u8) -> Option<u8> {
        match byte {
            1 => Some(b'G'),
            2 => Some(b'R'),
            3 => Some(b'C'),
            4 => Some(b'D'),
            5 => Some(b'F'),
            6 => Some(b'T'),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub(crate) struct ContextError {
    pub(crate) code: &'static str,
    pub(crate) message: String,
}

impl ContextError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub(crate) fn storage(message: impl Into<String>) -> Self {
        Self::new("STORAGE_ERROR", message)
    }
}

pub(crate) fn encode_snapshot(snapshot: &str) -> Result<(u64, Vec<u8>), ContextError> {
    let body = snapshot.strip_suffix('\n').unwrap_or(snapshot);
    let mut lines = body.split('\n');
    let first = lines
        .next()
        .ok_or_else(|| ContextError::new("INVALID_CONTEXT", "missing GEN line"))?;
    if first.as_bytes().contains(&b'\r') {
        return Err(ContextError::new(
            "INVALID_CONTEXT",
            "snapshot must not contain carriage returns",
        ));
    }
    let expected = first
        .strip_prefix("GEN\t")
        .ok_or_else(|| ContextError::new("INVALID_CONTEXT", "first line must be GEN<TAB>N"))?
        .parse::<u64>()
        .map_err(|_| ContextError::new("INVALID_CONTEXT", "invalid GEN value"))?;
    let new_generation = expected
        .checked_add(1)
        .ok_or_else(|| ContextError::new("INVALID_CONTEXT", "generation overflow"))?;

    let mut record_count = 0_usize;
    let mut text_bytes = 0_usize;
    for line in lines {
        if line.as_bytes().contains(&b'\r') {
            return Err(ContextError::new(
                "INVALID_CONTEXT",
                "snapshot must not contain carriage returns",
            ));
        }
        let (kind, text) = line
            .split_once('\t')
            .ok_or_else(|| ContextError::new("INVALID_CONTEXT", "record must contain a tab"))?;
        ContextKind::from_code(kind)
            .ok_or_else(|| ContextError::new("INVALID_CONTEXT", "invalid context kind"))?;
        if text.is_empty() {
            return Err(ContextError::new(
                "INVALID_CONTEXT",
                "record text must not be empty",
            ));
        }
        record_count += 1;
        if record_count > MAX_CONTEXT_RECORDS {
            return Err(ContextError::new(
                "INVALID_CONTEXT",
                "snapshot record count exceeds limit",
            ));
        }
        text_bytes = text_bytes
            .checked_add(text.len())
            .ok_or_else(|| ContextError::new("INVALID_CONTEXT", "snapshot text size overflow"))?;
        if text_bytes > MAX_CONTEXT_TEXT_BYTES {
            return Err(ContextError::new(
                "INVALID_CONTEXT",
                "snapshot text bytes exceed limit",
            ));
        }
    }

    let frame_bytes = FRAME_HEADER_BYTES
        .checked_add(record_count)
        .and_then(|value| value.checked_add(4_usize.checked_mul(record_count + 1)?))
        .and_then(|value| value.checked_add(text_bytes))
        .ok_or_else(|| ContextError::new("INVALID_CONTEXT", "frame size overflow"))?;
    if frame_bytes as u64 > MAX_SEGMENT_BYTES {
        return Err(ContextError::new(
            "INVALID_CONTEXT",
            "snapshot does not fit in one segment",
        ));
    }

    let mut frame = vec![0_u8; frame_bytes];
    frame[0..4].copy_from_slice(MAGIC);
    frame[4..6].copy_from_slice(&VERSION.to_le_bytes());
    frame[6..14].copy_from_slice(&new_generation.to_le_bytes());
    frame[14..18].copy_from_slice(&(frame_bytes as u32).to_le_bytes());
    frame[18..22].copy_from_slice(&(record_count as u32).to_le_bytes());
    frame[22..26].copy_from_slice(&(text_bytes as u32).to_le_bytes());

    let kinds_start = FRAME_HEADER_BYTES;
    let offsets_start = kinds_start + record_count;
    let text_start = offsets_start + 4 * (record_count + 1);
    let mut text_offset = 0_usize;
    frame[offsets_start..offsets_start + 4].copy_from_slice(&0_u32.to_le_bytes());

    for (index, line) in body.split('\n').skip(1).enumerate() {
        let (kind, text) = line.split_once('\t').unwrap();
        frame[kinds_start + index] = ContextKind::from_code(kind).unwrap() as u8;
        let start = text_start + text_offset;
        frame[start..start + text.len()].copy_from_slice(text.as_bytes());
        text_offset += text.len();
        let offset = offsets_start + 4 * (index + 1);
        frame[offset..offset + 4].copy_from_slice(&(text_offset as u32).to_le_bytes());
    }

    Ok((expected, frame))
}

pub(crate) fn validate_and_format(
    frame: &[u8],
    generation: u64,
    record_count: usize,
    text_bytes: usize,
) -> Result<String, ContextError> {
    let kinds_start = FRAME_HEADER_BYTES;
    let offsets_start = kinds_start + record_count;
    let text_start = offsets_start + 4 * (record_count + 1);
    if frame.len() != text_start + text_bytes {
        return Err(ContextError::storage("frame length does not match header"));
    }

    let first_offset =
        u32::from_le_bytes(frame[offsets_start..offsets_start + 4].try_into().unwrap()) as usize;
    if first_offset != 0 {
        return Err(ContextError::storage("first text offset is not zero"));
    }

    let mut output = String::with_capacity(text_bytes + record_count * 3 + 24);
    writeln!(&mut output, "GEN\t{generation}").unwrap();

    let mut start = 0_usize;
    for index in 0..record_count {
        let code = ContextKind::code(frame[kinds_start + index])
            .ok_or_else(|| ContextError::storage("invalid context kind"))?;
        let offset = offsets_start + 4 * (index + 1);
        let end = u32::from_le_bytes(frame[offset..offset + 4].try_into().unwrap()) as usize;
        if end < start || end > text_bytes {
            return Err(ContextError::storage("invalid text offsets"));
        }
        if end == start {
            return Err(ContextError::storage("record text is empty"));
        }
        let bytes = &frame[text_start + start..text_start + end];
        if bytes.iter().any(|byte| matches!(byte, b'\n' | b'\r')) {
            return Err(ContextError::storage(
                "record text contains a line separator",
            ));
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|_| ContextError::storage("record text is not valid UTF-8"))?;
        output.push(code as char);
        output.push('\t');
        output.push_str(text);
        output.push('\n');
        start = end;
    }
    if start != text_bytes {
        return Err(ContextError::storage(
            "final text offset does not match text bytes",
        ));
    }
    Ok(output)
}

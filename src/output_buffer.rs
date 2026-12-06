//! Pure bounded output capture used by managed processes and fuzz targets.

#[derive(Debug, PartialEq, Eq)]
pub enum SliceError {
    OffsetBeyondTotal,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct OutputSlice {
    pub text: String,
    pub next_offset: u64,
    pub total_bytes: u64,
    pub truncated: bool,
}

#[derive(Default)]
pub struct Buffer {
    bytes: Vec<u8>,
    total: u64,
}

impl Buffer {
    pub fn reset(&mut self) {
        self.bytes.clear();
        self.total = 0;
    }

    pub fn append(&mut self, chunk: &[u8], cap: usize) {
        self.total = self.total.saturating_add(chunk.len() as u64);
        let count = chunk.len().min(cap.saturating_sub(self.bytes.len()));
        let required = self.bytes.len() + count;
        let capacity = self.bytes.capacity();
        if required > capacity {
            let next = required.max(capacity.saturating_mul(2)).min(cap);
            self.bytes.reserve_exact(next - self.bytes.len());
        }
        self.bytes.extend_from_slice(&chunk[..count]);
    }

    pub fn slice(&self, offset: u64, limit: usize, cap: usize) -> Result<OutputSlice, SliceError> {
        if offset > self.total {
            return Err(SliceError::OffsetBeyondTotal);
        }

        let start = (offset as usize).min(self.bytes.len());
        let end = start.saturating_add(limit).min(self.bytes.len());
        let next_offset =
            if offset as usize >= self.bytes.len() && self.total > self.bytes.len() as u64 {
                self.total
            } else {
                end as u64
            };

        Ok(OutputSlice {
            text: String::from_utf8_lossy(&self.bytes[start..end]).into_owned(),
            next_offset,
            total_bytes: self.total,
            truncated: self.total > cap as u64,
        })
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.bytes.capacity()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_grows_only_for_captured_bytes_and_is_reused() {
        let cap = 1024;
        let mut buffer = Buffer::default();
        assert_eq!(buffer.capacity(), 0);
        buffer.append(b"", cap);
        assert_eq!(buffer.capacity(), 0);
        buffer.append(b"abc", cap);
        assert_eq!(buffer.capacity(), 3);
        buffer.append(b"d", cap);
        assert_eq!(buffer.capacity(), 6);
        for _ in 0..cap {
            buffer.append(b"x", cap);
            assert!(buffer.capacity() <= cap);
        }
        assert_eq!(buffer.len(), cap);
        assert_eq!(buffer.capacity(), cap);
        buffer.reset();
        assert_eq!(buffer.total(), 0);
        assert_eq!(buffer.len(), 0);
        assert_eq!(buffer.capacity(), cap);
        buffer.append(b"new", cap);
        assert_eq!(buffer.slice(0, cap, cap).unwrap().text, "new");
        assert_eq!(buffer.capacity(), cap);
    }

    #[test]
    fn bounded_capture_tracks_total_and_truncation() {
        let mut buffer = Buffer::default();
        buffer.append(b"abcdef", 4);
        assert_eq!(buffer.len(), 4);
        assert_eq!(buffer.total(), 6);
        assert_eq!(
            buffer.slice(0, 8, 4).unwrap(),
            OutputSlice {
                text: "abcd".into(),
                next_offset: 4,
                total_bytes: 6,
                truncated: true,
            }
        );
        assert_eq!(buffer.slice(4, 8, 4).unwrap().next_offset, 6);
        assert_eq!(buffer.slice(7, 8, 4), Err(SliceError::OffsetBeyondTotal));
    }
}

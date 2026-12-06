//! Persistent project context: flat immutable snapshots plus one append-only index.

use cap_std::fs::{Dir, OpenOptions as CapOpenOptions, OpenOptionsExt};
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

#[path = "context_format.rs"]
mod format;

pub(crate) use format::ContextError;
use format::{
    FRAME_HEADER_BYTES, MAGIC, MAX_CONTEXT_RECORDS, MAX_CONTEXT_TEXT_BYTES, MAX_SEGMENT_BYTES,
    VERSION, encode_snapshot, validate_and_format,
};

const INDEX_ENTRY_BYTES: u64 = 16;
const PRUNE_WATERMARK_BYTES: usize = 8;
const PRUNE_WATERMARK_FILE: &str = "context.pruned";

fn storage_error(error: io::Error) -> ContextError {
    ContextError::storage(error.to_string())
}

// All runtime path resolution stays relative to an existing directory capability.
fn marker_path(base: &Path, root_path: &Path, value: &str) -> Result<PathBuf, ContextError> {
    let path = Path::new(value.trim());
    if path.as_os_str().is_empty() {
        return Err(ContextError::storage("empty Git metadata pointer"));
    }
    if path.is_absolute() {
        path.strip_prefix(root_path)
            .map(Path::to_path_buf)
            .map_err(|_| ContextError::storage("Git metadata is outside startup workspace"))
    } else {
        Ok(base.join(path))
    }
}

pub(crate) fn resolve(
    root: &Dir,
    root_path: &Path,
    project: &Path,
    startup_common: Option<&Dir>,
) -> Result<(Dir, &'static str), ContextError> {
    if (project == Path::new(".") || project.as_os_str().is_empty())
        && let Some(common) = startup_common
    {
        return Ok((common.try_clone().map_err(storage_error)?, "rivet/context"));
    }

    let project_dir = root.open_dir(project).map_err(storage_error)?;
    let marker = match project_dir.symlink_metadata(".git") {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok((project_dir, ".rivet/context"));
        }
        Err(error) => return Err(storage_error(error)),
    };
    let git_path = if marker.is_dir() {
        project.join(".git")
    } else if marker.is_file() {
        let marker = read_marker(&project_dir, ".git")?;
        let value = marker
            .trim()
            .strip_prefix("gitdir:")
            .ok_or_else(|| ContextError::storage("invalid .git file"))?;
        marker_path(project, root_path, value)?
    } else {
        return Err(ContextError::storage("invalid .git marker type"));
    };
    let git_path = root.canonicalize(&git_path).map_err(storage_error)?;
    let git = root.open_dir(&git_path).map_err(storage_error)?;
    let common = match git.symlink_metadata("commondir") {
        Ok(meta) if meta.is_file() => {
            let value = read_marker(&git, "commondir")?;
            let path = marker_path(&git_path, root_path, &value)?;
            root.open_dir(path).map_err(storage_error)?
        }
        Ok(_) => return Err(ContextError::storage("invalid Git commondir marker type")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => git,
        Err(error) => return Err(storage_error(error)),
    };
    Ok((common, "rivet/context"))
}

fn open_regular(dir: &Dir, path: &Path, write: bool, create: bool) -> io::Result<File> {
    let mut options = CapOpenOptions::new();
    options
        .read(true)
        .write(write)
        .create_new(create)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let file = dir.open_with(path, &options)?.into_std();
    let meta = file.metadata()?;
    if !meta.is_file() || meta.nlink() != 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "context file must be a regular, unlinked file",
        ));
    }
    Ok(file)
}

fn read_marker(dir: &Dir, name: &str) -> Result<String, ContextError> {
    let mut text = String::new();
    open_regular(dir, Path::new(name), false, false)
        .map_err(storage_error)?
        .take(4097)
        .read_to_string(&mut text)
        .map_err(storage_error)?;
    if text.len() > 4096 {
        return Err(ContextError::storage("Git metadata pointer is too long"));
    }
    Ok(text)
}

fn open_storage(base: &Dir, relative: &str, create: bool) -> Result<Option<Dir>, ContextError> {
    let mut dir = base.try_clone().map_err(storage_error)?;
    let mut options = CapOpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW);
    // Each fixed storage component is opened without following links.
    for name in relative.split('/') {
        if create {
            match dir.create_dir(name) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(storage_error(error)),
            }
        }
        dir = match dir.open_with(name, &options) {
            Ok(file) => Dir::from_std_file(file.into_std()),
            Err(error) if error.kind() == io::ErrorKind::NotFound && !create => return Ok(None),
            Err(error) => return Err(storage_error(error)),
        };
    }
    Ok(Some(dir))
}

fn read_index_entry(file: &mut File, generation: u64) -> Result<(u64, u64), ContextError> {
    if generation == 0 {
        return Err(ContextError::new(
            "INVALID_GENERATION",
            "generation must be at least 1",
        ));
    }
    let position = generation
        .checked_sub(1)
        .and_then(|value| value.checked_mul(INDEX_ENTRY_BYTES))
        .ok_or_else(|| ContextError::new("INVALID_GENERATION", "generation is too large"))?;
    file.seek(SeekFrom::Start(position))
        .map_err(|error| ContextError::storage(format!("index seek failed: {error}")))?;
    let mut entry = [0_u8; INDEX_ENTRY_BYTES as usize];
    file.read_exact(&mut entry)
        .map_err(|error| ContextError::storage(format!("index read failed: {error}")))?;
    Ok((
        u64::from_le_bytes(entry[0..8].try_into().unwrap()),
        u64::from_le_bytes(entry[8..16].try_into().unwrap()),
    ))
}

fn read_frame_header(
    file: &mut File,
    offset: u64,
    generation: u64,
) -> Result<([u8; FRAME_HEADER_BYTES], usize, usize, usize), ContextError> {
    if offset
        .checked_add(FRAME_HEADER_BYTES as u64)
        .is_none_or(|end| end > MAX_SEGMENT_BYTES)
    {
        return Err(ContextError::storage(
            "frame header crosses segment boundary",
        ));
    }

    file.seek(SeekFrom::Start(offset))
        .map_err(|error| ContextError::storage(format!("segment seek failed: {error}")))?;
    let mut header = [0_u8; FRAME_HEADER_BYTES];
    file.read_exact(&mut header)
        .map_err(|error| ContextError::storage(format!("frame header read failed: {error}")))?;

    if &header[0..4] != MAGIC {
        return Err(ContextError::storage("invalid frame magic"));
    }
    if u16::from_le_bytes(header[4..6].try_into().unwrap()) != VERSION {
        return Err(ContextError::storage("invalid frame version"));
    }
    if u64::from_le_bytes(header[6..14].try_into().unwrap()) != generation {
        return Err(ContextError::storage(
            "frame generation does not match index",
        ));
    }

    let frame_bytes = u32::from_le_bytes(header[14..18].try_into().unwrap()) as usize;
    let record_count = u32::from_le_bytes(header[18..22].try_into().unwrap()) as usize;
    let text_bytes = u32::from_le_bytes(header[22..26].try_into().unwrap()) as usize;
    if record_count > MAX_CONTEXT_RECORDS {
        return Err(ContextError::storage("frame record count exceeds limit"));
    }
    if text_bytes > MAX_CONTEXT_TEXT_BYTES {
        return Err(ContextError::storage("frame text bytes exceed limit"));
    }

    let derived = FRAME_HEADER_BYTES
        .checked_add(record_count)
        .and_then(|value| value.checked_add(4_usize.checked_mul(record_count + 1)?))
        .and_then(|value| value.checked_add(text_bytes))
        .ok_or_else(|| ContextError::storage("frame size overflow"))?;
    if frame_bytes != derived {
        return Err(ContextError::storage("invalid frame size"));
    }
    if frame_bytes as u64 > MAX_SEGMENT_BYTES
        || offset
            .checked_add(frame_bytes as u64)
            .is_none_or(|end| end > MAX_SEGMENT_BYTES)
    {
        return Err(ContextError::storage("frame crosses segment boundary"));
    }

    Ok((header, frame_bytes, record_count, text_bytes))
}

fn pruned_before_segment(dir: &Dir) -> Result<Option<u64>, ContextError> {
    let path = Path::new(PRUNE_WATERMARK_FILE);
    let bytes = match open_regular(dir, path, false, false).and_then(|file| {
        let mut bytes = Vec::new();
        file.take((PRUNE_WATERMARK_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    }) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(ContextError::storage(format!(
                "{}: {error}",
                path.display()
            )));
        }
    };
    if bytes.len() != PRUNE_WATERMARK_BYTES {
        return Err(ContextError::storage("invalid context prune watermark"));
    }
    let segment = u64::from_le_bytes(bytes.try_into().unwrap());
    if segment == 0 {
        return Err(ContextError::storage(
            "invalid zero context prune watermark",
        ));
    }
    Ok(Some(segment))
}

fn record_pruned_before_segment(dir: &Dir, segment: u64) -> Result<(), ContextError> {
    if segment == 0 {
        return Ok(());
    }
    if pruned_before_segment(dir)?.is_some_and(|current| current >= segment) {
        return Ok(());
    }

    let path = Path::new(PRUNE_WATERMARK_FILE);
    let temporary = Path::new("context.pruned.tmp");
    // Discard a stale temporary name without following it.
    match dir.remove_file(temporary) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(storage_error(error)),
    }
    let mut file = open_regular(dir, temporary, true, true)
        .map_err(|error| ContextError::storage(format!("{}: {error}", temporary.display())))?;
    file.write_all(&segment.to_le_bytes())
        .map_err(|error| ContextError::storage(format!("prune watermark write failed: {error}")))?;
    file.sync_all()
        .map_err(|error| ContextError::storage(format!("prune watermark sync failed: {error}")))?;
    dir.rename(temporary, dir, path)
        .map_err(|error| ContextError::storage(format!("{}: {error}", path.display())))?;
    sync_dir(dir)
}

fn sync_dir(dir: &Dir) -> Result<(), ContextError> {
    dir.open(".")
        .and_then(|file| file.sync_all())
        .map_err(storage_error)
}

pub(crate) fn read(
    base: &Dir,
    relative: &str,
    generation: Option<u64>,
) -> Result<String, ContextError> {
    let Some(dir) = open_storage(base, relative, false)? else {
        return match generation {
            None => Ok("GEN\t0\n".into()),
            Some(_) => Err(ContextError::new(
                "INVALID_GENERATION",
                "no persisted context exists",
            )),
        };
    };
    let index_path = Path::new("context.idx");
    let mut index = match open_regular(&dir, index_path, false, false) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return match generation {
                None => Ok("GEN\t0\n".into()),
                Some(_) => Err(ContextError::new(
                    "INVALID_GENERATION",
                    "no persisted context exists",
                )),
            };
        }
        Err(error) => {
            return Err(ContextError::storage(format!(
                "{}: {error}",
                index_path.display()
            )));
        }
    };

    let index_len = index
        .metadata()
        .map_err(|error| ContextError::storage(format!("index metadata failed: {error}")))?
        .len();
    let latest = index_len / INDEX_ENTRY_BYTES;
    if latest == 0 {
        return match generation {
            None => Ok("GEN\t0\n".into()),
            Some(_) => Err(ContextError::new(
                "INVALID_GENERATION",
                "no persisted context exists",
            )),
        };
    }

    let wanted = generation.unwrap_or(latest);
    if wanted == 0 || wanted > latest {
        return Err(ContextError::new(
            "INVALID_GENERATION",
            format!("generation {wanted} is outside retained index range 1..={latest}"),
        ));
    }

    let (virtual_offset, _) = read_index_entry(&mut index, wanted)?;
    let segment_id = virtual_offset / MAX_SEGMENT_BYTES;
    let offset = virtual_offset % MAX_SEGMENT_BYTES;
    let segment_path = PathBuf::from(format!("context.{segment_id:06}.bin"));
    let mut segment = match open_regular(&dir, &segment_path, false, false) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if pruned_before_segment(&dir)?
                .is_some_and(|first_retained| segment_id < first_retained)
            {
                return Err(ContextError::new(
                    "GENERATION_EXPIRED",
                    format!("generation {wanted} has been pruned"),
                ));
            }
            return Err(ContextError::storage(format!(
                "missing retained segment {}",
                segment_path.display()
            )));
        }
        Err(error) => {
            return Err(ContextError::storage(format!(
                "{}: {error}",
                segment_path.display()
            )));
        }
    };

    let (header, frame_bytes, record_count, text_bytes) =
        read_frame_header(&mut segment, offset, wanted)?;
    let mut frame = vec![0_u8; frame_bytes];
    frame[..FRAME_HEADER_BYTES].copy_from_slice(&header);
    segment
        .read_exact(&mut frame[FRAME_HEADER_BYTES..])
        .map_err(|error| ContextError::storage(format!("frame read failed: {error}")))?;
    validate_and_format(&frame, wanted, record_count, text_bytes)
}

pub(crate) fn checkpoint(
    base: &Dir,
    relative: &str,
    snapshot: &str,
    mutation: &Mutex<()>,
) -> Result<u64, ContextError> {
    let (expected, frame) = encode_snapshot(snapshot)?;
    if expected == 0 {
        let record_count = u32::from_le_bytes(frame[18..22].try_into().unwrap()) as usize;
        if record_count == 0 {
            return Err(ContextError::new(
                "INVALID_CONTEXT",
                "initial checkpoint must contain at least one record",
            ));
        }
    }
    let new_generation = expected + 1;
    let _guard = mutation
        .lock()
        .map_err(|_| ContextError::storage("mutation lock is poisoned"))?;

    let dir = open_storage(base, relative, true)?.expect("created context directory");
    let index_path = Path::new("context.idx");
    let mut index = match open_regular(&dir, index_path, true, false) {
        Ok(file) => Some(file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(ContextError::storage(format!(
                "{}: {error}",
                index_path.display()
            )));
        }
    };

    let mut latest = 0_u64;
    if let Some(file) = index.as_mut() {
        let index_len = file
            .metadata()
            .map_err(|error| ContextError::storage(format!("index metadata failed: {error}")))?
            .len();
        let committed = index_len / INDEX_ENTRY_BYTES * INDEX_ENTRY_BYTES;
        if committed != index_len {
            file.set_len(committed).map_err(|error| {
                ContextError::storage(format!("index recovery failed: {error}"))
            })?;
        }
        latest = committed / INDEX_ENTRY_BYTES;
    }

    if expected != latest {
        return Err(ContextError::new(
            "CONTEXT_CHANGED",
            format!("expected generation {expected}, current generation is {latest}"),
        ));
    }

    let (current_segment, committed_end) = if latest == 0 {
        (0_u64, 0_u64)
    } else {
        let file = index
            .as_mut()
            .ok_or_else(|| ContextError::storage("index disappeared during checkpoint"))?;
        let (virtual_offset, _) = read_index_entry(file, latest)?;
        let segment_id = virtual_offset / MAX_SEGMENT_BYTES;
        let offset = virtual_offset % MAX_SEGMENT_BYTES;
        let path = PathBuf::from(format!("context.{segment_id:06}.bin"));
        let mut segment = open_regular(&dir, &path, false, false)
            .map_err(|error| ContextError::storage(format!("{}: {error}", path.display())))?;
        let (_, frame_bytes, _, _) = read_frame_header(&mut segment, offset, latest)?;
        let end = offset
            .checked_add(frame_bytes as u64)
            .ok_or_else(|| ContextError::storage("committed frame end overflow"))?;
        (segment_id, end)
    };

    let (target_segment, target_offset) = if committed_end + frame.len() as u64 <= MAX_SEGMENT_BYTES
    {
        (current_segment, committed_end)
    } else {
        (
            current_segment
                .checked_add(1)
                .ok_or_else(|| ContextError::storage("segment id overflow"))?,
            0,
        )
    };
    let segment_path = PathBuf::from(format!("context.{target_segment:06}.bin"));
    let (mut segment, segment_created) = match open_regular(&dir, &segment_path, true, false) {
        Ok(file) => (file, false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => (
            open_regular(&dir, &segment_path, true, true).map_err(|error| {
                ContextError::storage(format!("{}: {error}", segment_path.display()))
            })?,
            true,
        ),
        Err(error) => {
            return Err(ContextError::storage(format!(
                "{}: {error}",
                segment_path.display()
            )));
        }
    };
    let segment_len = if segment_created {
        0
    } else {
        segment
            .metadata()
            .map_err(|error| ContextError::storage(format!("segment metadata failed: {error}")))?
            .len()
    };
    if segment_len < target_offset {
        return Err(ContextError::storage(
            "committed segment is shorter than the indexed frame end",
        ));
    }
    if segment_len != target_offset {
        segment
            .set_len(target_offset)
            .map_err(|error| ContextError::storage(format!("orphan recovery failed: {error}")))?;
    }
    if segment_created {
        sync_dir(&dir)?;
    }
    if target_offset != 0 {
        segment
            .seek(SeekFrom::Start(target_offset))
            .map_err(|error| ContextError::storage(format!("segment seek failed: {error}")))?;
    }
    segment
        .write_all(&frame)
        .map_err(|error| ContextError::storage(format!("frame append failed: {error}")))?;
    segment
        .sync_all()
        .map_err(|error| ContextError::storage(format!("segment sync failed: {error}")))?;

    if index.is_none() {
        index = Some(open_regular(&dir, index_path, true, true).map_err(|error| {
            ContextError::storage(format!("{}: {error}", index_path.display()))
        })?);
        sync_dir(&dir)?;
    }

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| ContextError::storage("system clock is before Unix epoch"))?
        .as_secs();
    let virtual_offset = target_segment
        .checked_mul(MAX_SEGMENT_BYTES)
        .and_then(|value| value.checked_add(target_offset))
        .ok_or_else(|| ContextError::storage("virtual offset overflow"))?;
    let mut entry = [0_u8; INDEX_ENTRY_BYTES as usize];
    entry[0..8].copy_from_slice(&virtual_offset.to_le_bytes());
    entry[8..16].copy_from_slice(&timestamp.to_le_bytes());

    let file = index.as_mut().unwrap();
    file.write_all(&entry)
        .map_err(|error| ContextError::storage(format!("index append failed: {error}")))?;
    file.sync_all()
        .map_err(|error| ContextError::storage(format!("index sync failed: {error}")))?;
    Ok(new_generation)
}

#[allow(dead_code)]
pub(crate) fn prune(
    base: &Dir,
    relative: &str,
    cutoff_unix_time_s: u64,
    min_generations_to_keep: u64,
    mutation: &Mutex<()>,
) -> Result<(), ContextError> {
    let _guard = mutation
        .lock()
        .map_err(|_| ContextError::storage("mutation lock is poisoned"))?;
    let Some(dir) = open_storage(base, relative, false)? else {
        return Ok(());
    };
    let index_path = Path::new("context.idx");
    let mut index = match open_regular(&dir, index_path, true, false) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(ContextError::storage(format!(
                "{}: {error}",
                index_path.display()
            )));
        }
    };

    let index_len = index
        .metadata()
        .map_err(|error| ContextError::storage(format!("index metadata failed: {error}")))?
        .len();
    let committed_index_bytes = index_len / INDEX_ENTRY_BYTES * INDEX_ENTRY_BYTES;
    if committed_index_bytes != index_len {
        index
            .set_len(committed_index_bytes)
            .map_err(|error| ContextError::storage(format!("index recovery failed: {error}")))?;
    }
    let latest = committed_index_bytes / INDEX_ENTRY_BYTES;
    if latest == 0 {
        return Ok(());
    }

    let (latest_virtual_offset, _) = read_index_entry(&mut index, latest)?;
    let current_segment = latest_virtual_offset / MAX_SEGMENT_BYTES;
    let first_protected = if min_generations_to_keep == 0 {
        latest.saturating_add(1)
    } else {
        latest.saturating_sub(min_generations_to_keep - 1).max(1)
    };

    index
        .seek(SeekFrom::Start(0))
        .map_err(|error| ContextError::storage(format!("index seek failed: {error}")))?;
    let mut index = BufReader::new(index);
    let mut keep_from_segment = current_segment;
    let mut previous_segment = 0_u64;
    for generation in 1..=latest {
        let mut entry = [0_u8; INDEX_ENTRY_BYTES as usize];
        index
            .read_exact(&mut entry)
            .map_err(|error| ContextError::storage(format!("index read failed: {error}")))?;
        let virtual_offset = u64::from_le_bytes(entry[0..8].try_into().unwrap());
        let unix_time_s = u64::from_le_bytes(entry[8..16].try_into().unwrap());
        let segment_id = virtual_offset / MAX_SEGMENT_BYTES;
        if generation > 1 && segment_id < previous_segment {
            return Err(ContextError::storage(
                "index segment order is not monotonic",
            ));
        }
        if segment_id > current_segment {
            return Err(ContextError::storage("index points beyond current segment"));
        }
        previous_segment = segment_id;

        let eligible = generation < first_protected
            && unix_time_s < cutoff_unix_time_s
            && segment_id < current_segment;
        if !eligible {
            keep_from_segment = segment_id;
            break;
        }
    }

    if keep_from_segment == 0 {
        return Ok(());
    }

    record_pruned_before_segment(&dir, keep_from_segment)?;

    let mut removed = false;
    let entries = dir.entries().map_err(storage_error)?;
    for entry in entries {
        let entry = entry.map_err(|error| ContextError::storage(error.to_string()))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(segment_id) = name
            .strip_prefix("context.")
            .and_then(|value| value.strip_suffix(".bin"))
            .filter(|value| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|value| value.parse::<u64>().ok())
        else {
            continue;
        };
        if segment_id < keep_from_segment && segment_id < current_segment {
            dir.remove_file(entry.file_name()).map_err(storage_error)?;
            removed = true;
        }
    }
    if removed {
        sync_dir(&dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs::{self, OpenOptions},
        sync::atomic::{AtomicU64, Ordering},
    };
    fn fixture(workspace: &Path) -> Dir {
        Dir::open_ambient_dir(workspace, cap_std::ambient_authority()).unwrap()
    }
    fn context_dir(workspace: &Path) -> Result<PathBuf, ContextError> {
        Ok(workspace.join(".rivet/context"))
    }
    fn read(workspace: &Path, generation: Option<u64>) -> Result<String, ContextError> {
        super::read(&fixture(workspace), ".rivet/context", generation)
    }
    fn checkpoint(
        workspace: &Path,
        snapshot: &str,
        mutation: &Mutex<()>,
    ) -> Result<u64, ContextError> {
        super::checkpoint(&fixture(workspace), ".rivet/context", snapshot, mutation)
    }
    fn prune(
        workspace: &Path,
        cutoff: u64,
        keep: u64,
        mutation: &Mutex<()>,
    ) -> Result<(), ContextError> {
        super::prune(
            &fixture(workspace),
            ".rivet/context",
            cutoff,
            keep,
            mutation,
        )
    }

    static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

    fn temp_workspace(label: &str) -> PathBuf {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("rivet-context-{label}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn frame(snapshot: &str) -> (u64, Vec<u8>) {
        encode_snapshot(snapshot).unwrap()
    }

    #[test]
    fn empty_snapshot_round_trip() {
        let (_, bytes) = frame("GEN\t0\n");
        let mut file_path = temp_workspace("empty");
        file_path.push("frame.bin");
        fs::write(&file_path, &bytes).unwrap();
        let mut file = File::open(&file_path).unwrap();
        let (_, size, records, text) = read_frame_header(&mut file, 0, 1).unwrap();
        assert_eq!(size, bytes.len());
        assert_eq!(
            validate_and_format(&bytes, 1, records, text).unwrap(),
            "GEN\t1\n"
        );
        let _ = fs::remove_dir_all(file_path.parent().unwrap());
    }

    #[test]
    fn non_empty_snapshot_round_trip() {
        let (_, bytes) = frame("GEN\t7\nG\tKeep it flat.\nD\tUse immutable snapshots.\n");
        let mut file_path = temp_workspace("roundtrip");
        file_path.push("frame.bin");
        fs::write(&file_path, &bytes).unwrap();
        let mut file = File::open(&file_path).unwrap();
        let (_, _, records, text) = read_frame_header(&mut file, 0, 8).unwrap();
        assert_eq!(
            validate_and_format(&bytes, 8, records, text).unwrap(),
            "GEN\t8\nG\tKeep it flat.\nD\tUse immutable snapshots.\n"
        );
        let _ = fs::remove_dir_all(file_path.parent().unwrap());
    }

    #[test]
    fn invalid_snapshot_text_is_rejected() {
        for snapshot in [
            "",
            "GEN 0",
            "GEN\tx",
            "GEN\t0\nX\tbad",
            "GEN\t0\nG\t",
            "GEN\t0\r\nG\tbad",
        ] {
            assert!(encode_snapshot(snapshot).is_err(), "{snapshot:?}");
        }
    }

    #[test]
    fn malformed_frame_fields_are_rejected() {
        let (_, bytes) = frame("GEN\t0\nG\talpha\n");
        for mutate in [
            |value: &mut Vec<u8>| value[0] = b'X',
            |value: &mut Vec<u8>| value[4] = 2,
            |value: &mut Vec<u8>| value[14] = 0,
        ] {
            let mut value = bytes.clone();
            mutate(&mut value);
            let workspace = temp_workspace("bad-frame");
            let path = workspace.join("frame.bin");
            fs::write(&path, &value).unwrap();
            let mut file = File::open(&path).unwrap();
            assert!(read_frame_header(&mut file, 0, 1).is_err());
            let _ = fs::remove_dir_all(workspace);
        }
    }

    #[test]
    fn invalid_kind_offsets_and_utf8_are_rejected() {
        let (_, bytes) = frame("GEN\t0\nG\talpha\n");
        let kinds = FRAME_HEADER_BYTES;
        let offsets = kinds + 1;
        let text = offsets + 8;

        let mut invalid_kind = bytes.clone();
        invalid_kind[kinds] = 9;
        assert!(validate_and_format(&invalid_kind, 1, 1, 5).is_err());

        let mut invalid_offsets = bytes.clone();
        invalid_offsets[offsets + 4..offsets + 8].copy_from_slice(&6_u32.to_le_bytes());
        assert!(validate_and_format(&invalid_offsets, 1, 1, 5).is_err());

        let mut invalid_utf8 = bytes;
        invalid_utf8[text] = 0xff;
        assert!(validate_and_format(&invalid_utf8, 1, 1, 5).is_err());
    }

    #[test]
    fn index_entry_is_fixed_width_and_round_trips_timestamp() {
        let workspace = temp_workspace("index");
        let path = workspace.join("index");
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .unwrap();
        file.write_all(&123_u64.to_le_bytes()).unwrap();
        file.write_all(&456_u64.to_le_bytes()).unwrap();
        file.flush().unwrap();
        let (offset, time) = read_index_entry(&mut file, 1).unwrap();
        assert_eq!((offset, time), (123, 456));
        assert_eq!(fs::metadata(path).unwrap().len(), INDEX_ENTRY_BYTES);
        let _ = fs::remove_dir_all(workspace);
    }

    #[test]
    fn first_checkpoint_read_history_and_stale_detection() {
        let workspace = temp_workspace("checkpoint");
        let mutation = Mutex::new(());
        assert_eq!(read(&workspace, None).unwrap(), "GEN\t0\n");
        assert_eq!(
            checkpoint(&workspace, "GEN\t0\nG\tfirst\n", &mutation).unwrap(),
            1
        );
        assert_eq!(
            checkpoint(&workspace, "GEN\t1\nG\tsecond\n", &mutation).unwrap(),
            2
        );
        assert_eq!(read(&workspace, Some(1)).unwrap(), "GEN\t1\nG\tfirst\n");
        assert_eq!(read(&workspace, None).unwrap(), "GEN\t2\nG\tsecond\n");
        let error = checkpoint(&workspace, "GEN\t1\nG\tstale\n", &mutation).unwrap_err();
        assert_eq!(error.code, "CONTEXT_CHANGED");
        assert_eq!(read(&workspace, None).unwrap(), "GEN\t2\nG\tsecond\n");
        let _ = fs::remove_dir_all(workspace);
    }

    #[test]
    fn reader_ignores_partial_index_tail_and_writer_truncates_it() {
        let workspace = temp_workspace("partial-index");
        let mutation = Mutex::new(());
        checkpoint(&workspace, "GEN\t0\nG\tone\n", &mutation).unwrap();
        let dir = context_dir(&workspace).unwrap();
        let index_path = dir.join("context.idx");
        OpenOptions::new()
            .append(true)
            .open(&index_path)
            .unwrap()
            .write_all(&[1, 2, 3])
            .unwrap();
        assert_eq!(read(&workspace, None).unwrap(), "GEN\t1\nG\tone\n");
        checkpoint(&workspace, "GEN\t1\nG\ttwo\n", &mutation).unwrap();
        assert_eq!(
            fs::metadata(index_path).unwrap().len(),
            2 * INDEX_ENTRY_BYTES
        );
        let _ = fs::remove_dir_all(workspace);
    }

    #[test]
    fn orphan_segment_tail_is_truncated_before_append() {
        let workspace = temp_workspace("orphan");
        let mutation = Mutex::new(());
        checkpoint(&workspace, "GEN\t0\nG\tone\n", &mutation).unwrap();
        let dir = context_dir(&workspace).unwrap();
        let segment = dir.join("context.000000.bin");
        let committed = fs::metadata(&segment).unwrap().len();
        OpenOptions::new()
            .append(true)
            .open(&segment)
            .unwrap()
            .write_all(b"orphan")
            .unwrap();
        checkpoint(&workspace, "GEN\t1\nG\ttwo\n", &mutation).unwrap();
        let (_, second) = frame("GEN\t1\nG\ttwo\n");
        assert_eq!(
            fs::metadata(segment).unwrap().len(),
            committed + second.len() as u64
        );
        let _ = fs::remove_dir_all(workspace);
    }

    #[test]
    fn rotates_when_next_frame_does_not_fit() {
        let workspace = temp_workspace("rotate");
        let mutation = Mutex::new(());
        let dir = context_dir(&workspace).unwrap();
        fs::create_dir_all(&dir).unwrap();
        let (_, first) = frame("GEN\t0\nG\tone\n");
        let offset = MAX_SEGMENT_BYTES - first.len() as u64;
        let segment0 = dir.join("context.000000.bin");
        let mut segment = File::create(&segment0).unwrap();
        segment.set_len(offset).unwrap();
        segment.seek(SeekFrom::Start(offset)).unwrap();
        segment.write_all(&first).unwrap();
        segment.sync_all().unwrap();
        let mut index = File::create(dir.join("context.idx")).unwrap();
        index.write_all(&offset.to_le_bytes()).unwrap();
        index.write_all(&1_u64.to_le_bytes()).unwrap();
        index.sync_all().unwrap();

        checkpoint(&workspace, "GEN\t1\nG\ttwo\n", &mutation).unwrap();
        assert!(dir.join("context.000001.bin").is_file());
        assert_eq!(read(&workspace, None).unwrap(), "GEN\t2\nG\ttwo\n");
        let _ = fs::remove_dir_all(workspace);
    }

    #[test]
    fn pruned_generation_is_distinct_from_missing_retained_segment() {
        let workspace = temp_workspace("expired");
        let mutation = Mutex::new(());
        let dir = context_dir(&workspace).unwrap();
        fs::create_dir_all(&dir).unwrap();

        let (_, first) = frame("GEN\t0\nG\tone\n");
        let (_, second) = frame("GEN\t1\nG\ttwo\n");
        fs::write(dir.join("context.000000.bin"), &first).unwrap();
        fs::write(dir.join("context.000001.bin"), &second).unwrap();
        let mut index = File::create(dir.join("context.idx")).unwrap();
        index.write_all(&0_u64.to_le_bytes()).unwrap();
        index.write_all(&1_u64.to_le_bytes()).unwrap();
        index.write_all(&MAX_SEGMENT_BYTES.to_le_bytes()).unwrap();
        index.write_all(&100_u64.to_le_bytes()).unwrap();
        index.sync_all().unwrap();

        prune(&workspace, 50, 1, &mutation).unwrap();
        let expired = read(&workspace, Some(1)).unwrap_err();
        assert_eq!(expired.code, "GENERATION_EXPIRED");

        fs::remove_file(dir.join("context.000001.bin")).unwrap();
        let missing = read(&workspace, Some(2)).unwrap_err();
        assert_eq!(missing.code, "STORAGE_ERROR");
        let _ = fs::remove_dir_all(workspace);
    }

    #[test]
    fn missing_old_segment_without_prune_is_storage_error() {
        let workspace = temp_workspace("missing-old");
        let dir = context_dir(&workspace).unwrap();
        fs::create_dir_all(&dir).unwrap();

        let (_, first) = frame("GEN\t0\nG\tone\n");
        let (_, second) = frame("GEN\t1\nG\ttwo\n");
        fs::write(dir.join("context.000000.bin"), &first).unwrap();
        fs::write(dir.join("context.000001.bin"), &second).unwrap();
        let mut index = File::create(dir.join("context.idx")).unwrap();
        index.write_all(&0_u64.to_le_bytes()).unwrap();
        index.write_all(&1_u64.to_le_bytes()).unwrap();
        index.write_all(&MAX_SEGMENT_BYTES.to_le_bytes()).unwrap();
        index.write_all(&2_u64.to_le_bytes()).unwrap();
        index.sync_all().unwrap();

        fs::remove_file(dir.join("context.000000.bin")).unwrap();
        let missing = read(&workspace, Some(1)).unwrap_err();
        assert_eq!(missing.code, "STORAGE_ERROR");
        let _ = fs::remove_dir_all(workspace);
    }

    #[test]
    fn retention_deletes_only_whole_prefix_segments() {
        let workspace = temp_workspace("prune");
        let mutation = Mutex::new(());
        let dir = context_dir(&workspace).unwrap();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("context.000000.bin"), b"old").unwrap();
        fs::write(dir.join("context.000001.bin"), b"mixed").unwrap();
        fs::write(dir.join("context.000002.bin"), b"current").unwrap();

        let mut index = File::create(dir.join("context.idx")).unwrap();
        for (offset, time) in [
            (0_u64, 10_u64),
            (MAX_SEGMENT_BYTES, 10),
            (MAX_SEGMENT_BYTES + 10, 100),
            (2 * MAX_SEGMENT_BYTES, 10),
        ] {
            index.write_all(&offset.to_le_bytes()).unwrap();
            index.write_all(&time.to_le_bytes()).unwrap();
        }
        index.sync_all().unwrap();

        prune(&workspace, 50, 1, &mutation).unwrap();
        assert!(!dir.join("context.000000.bin").exists());
        assert!(dir.join("context.000001.bin").exists());
        assert!(dir.join("context.000002.bin").exists());
        assert_eq!(
            fs::metadata(dir.join("context.idx")).unwrap().len(),
            4 * INDEX_ENTRY_BYTES
        );
        let _ = fs::remove_dir_all(workspace);
    }

    #[test]
    fn sibling_projects_use_distinct_context_directories() {
        let root = temp_workspace("sibling-projects");
        let project_a = root.join("a");
        let project_b = root.join("b");
        fs::create_dir_all(&project_a).unwrap();
        fs::create_dir_all(&project_b).unwrap();

        assert_ne!(
            context_dir(&project_a).unwrap(),
            context_dir(&project_b).unwrap()
        );
        assert_eq!(
            context_dir(&project_a).unwrap(),
            project_a.join(".rivet/context")
        );
        assert_eq!(
            context_dir(&project_b).unwrap(),
            project_b.join(".rivet/context")
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn first_empty_checkpoint_is_rejected() {
        let workspace = temp_workspace("empty-checkpoint");
        let mutation = Mutex::new(());
        let error = checkpoint(&workspace, "GEN\t0\n", &mutation).unwrap_err();
        assert_eq!(error.code, "INVALID_CONTEXT");
        assert_eq!(read(&workspace, None).unwrap(), "GEN\t0\n");
        let _ = fs::remove_dir_all(workspace);
    }

    #[test]
    fn storage_rejects_external_directory_and_file_links() {
        use std::os::unix::fs::symlink;
        let base = temp_workspace("confinement");
        let project = base.join("project");
        let outside = base.join("outside");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let sentinel = outside.join("sentinel");
        fs::write(&sentinel, b"unchanged").unwrap();
        let mutation = Mutex::new(());
        symlink(&outside, project.join(".rivet")).unwrap();
        assert!(checkpoint(&project, "GEN\t0\nG\tfirst\n", &mutation).is_err());
        assert!(!outside.join("context").exists());
        fs::remove_file(project.join(".rivet")).unwrap();
        let local = project.join("local");
        fs::create_dir(&local).unwrap();
        symlink(&local, project.join(".rivet")).unwrap();
        assert!(checkpoint(&project, "GEN\t0\nG\tfirst\n", &mutation).is_err());
        assert!(!local.join("context").exists());
        fs::remove_file(project.join(".rivet")).unwrap();
        let storage = project.join(".rivet/context");
        fs::create_dir_all(&storage).unwrap();
        for hard in [false, true] {
            for name in ["context.idx", "context.000000.bin"] {
                let target = storage.join(name);
                if hard {
                    fs::hard_link(&sentinel, &target).unwrap();
                } else {
                    symlink(&sentinel, &target).unwrap();
                }
                assert!(checkpoint(&project, "GEN\t0\nG\tfirst\n", &mutation).is_err());
                if name == "context.idx" {
                    assert!(read(&project, None).is_err());
                }
                assert_eq!(fs::read(&sentinel).unwrap(), b"unchanged");
                fs::remove_file(target).unwrap();
            }
        }
        assert_eq!(
            checkpoint(&project, "GEN\t0\nG\tfirst\n", &mutation).unwrap(),
            1
        );
        assert_eq!(read(&project, None).unwrap(), "GEN\t1\nG\tfirst\n");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn runtime_metadata_cannot_add_external_authority() {
        use std::os::unix::fs::symlink;
        let base = temp_workspace("metadata");
        let workspace = base.join("workspace");
        let project = workspace.join("project");
        let outside = base.join("outside");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let root = fixture(&workspace);
        let canonical = fs::canonicalize(&workspace).unwrap();
        let marker = project.join(".git");
        fs::write(&marker, format!("gitdir: {}\n", outside.display())).unwrap();
        assert!(resolve(&root, &canonical, Path::new("project"), None).is_err());
        fs::write(&marker, "gitdir: ../../outside\n").unwrap();
        assert!(resolve(&root, &canonical, Path::new("project"), None).is_err());
        fs::remove_file(&marker).unwrap();
        symlink(&outside, &marker).unwrap();
        assert!(resolve(&root, &canonical, Path::new("project"), None).is_err());
        fs::remove_file(&marker).unwrap();
        fs::create_dir(&marker).unwrap();
        fs::write(marker.join("commondir"), format!("{}\n", outside.display())).unwrap();
        assert!(resolve(&root, &canonical, Path::new("project"), None).is_err());
        fs::write(marker.join("commondir"), "../../../outside\n").unwrap();
        assert!(resolve(&root, &canonical, Path::new("project"), None).is_err());
        fs::remove_file(marker.join("commondir")).unwrap();
        let (dir, relative) = resolve(&root, &canonical, Path::new("project"), None).unwrap();
        super::checkpoint(&dir, relative, "GEN\t0\nG\tlocal\n", &Mutex::new(())).unwrap();
        assert!(marker.join("rivet/context/context.idx").is_file());
        assert!(!outside.join("rivet").exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn startup_common_capability_is_not_redirected_by_marker_changes() {
        let base = temp_workspace("startup-capability");
        let workspace = base.join("workspace");
        let common = base.join("common");
        let outside = base.join("outside");
        for path in [&workspace, &common, &outside] {
            fs::create_dir_all(path).unwrap();
        }
        let root = fixture(&workspace);
        let grant = fixture(&common);
        let canonical = fs::canonicalize(&workspace).unwrap();
        fs::write(
            workspace.join(".git"),
            format!("gitdir: {}\n", outside.display()),
        )
        .unwrap();
        let (dir, relative) = resolve(&root, &canonical, Path::new("."), Some(&grant)).unwrap();
        super::checkpoint(&dir, relative, "GEN\t0\nG\tstable\n", &Mutex::new(())).unwrap();
        assert!(common.join("rivet/context/context.idx").is_file());
        assert!(!outside.join("rivet").exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn git_worktrees_share_common_context_directory() {
        let root = temp_workspace("worktree");
        let common = root.join("repo.git");
        let git_dir = common.join("worktrees/w1");
        let workspace = root.join("w1");
        fs::create_dir_all(&git_dir).unwrap();
        fs::create_dir_all(&workspace).unwrap();
        fs::write(workspace.join(".git"), "gitdir: ../repo.git/worktrees/w1\n").unwrap();
        fs::write(git_dir.join("commondir"), "../..\n").unwrap();

        let root_dir = fixture(&root);
        let canonical_root = fs::canonicalize(&root).unwrap();
        let (dir, relative) = resolve(&root_dir, &canonical_root, Path::new("w1"), None).unwrap();
        super::checkpoint(&dir, relative, "GEN\t0\nG\tshared\n", &Mutex::new(())).unwrap();
        assert!(common.join("rivet/context/context.idx").is_file());
        assert_eq!(
            super::read(&dir, relative, None).unwrap(),
            "GEN\t1\nG\tshared\n"
        );
        let second = root.join("w2");
        let second_git = common.join("worktrees/w2");
        fs::create_dir_all(&second).unwrap();
        fs::create_dir_all(&second_git).unwrap();
        fs::write(second.join(".git"), "gitdir: ../repo.git/worktrees/w2\n").unwrap();
        fs::write(second_git.join("commondir"), "../..\n").unwrap();
        let (second_dir, relative) =
            resolve(&root_dir, &canonical_root, Path::new("w2"), None).unwrap();
        assert_eq!(
            super::read(&second_dir, relative, None).unwrap(),
            "GEN\t1\nG\tshared\n"
        );
        assert_eq!(
            super::checkpoint(
                &second_dir,
                relative,
                "GEN\t1\nG\tsecond\n",
                &Mutex::new(())
            )
            .unwrap(),
            2
        );
        assert_eq!(
            super::read(&dir, relative, None).unwrap(),
            "GEN\t2\nG\tsecond\n"
        );
        let _ = fs::remove_dir_all(root);
    }
}

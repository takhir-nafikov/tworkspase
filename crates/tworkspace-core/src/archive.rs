use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub const MAX_EPUB_ARCHIVE_BYTES: u64 = 250 * 1024 * 1024;
pub const MAX_EPUB_TOTAL_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_EPUB_ENTRY_UNCOMPRESSED_BYTES: u64 = 100 * 1024 * 1024;
pub const MAX_EPUB_ENTRIES: u16 = 10_000;
const MAX_CENTRAL_DIRECTORY_BYTES: u32 = 16 * 1024 * 1024;
const EOCD_SIGNATURE: &[u8; 4] = b"PK\x05\x06";
const CENTRAL_SIGNATURE: &[u8; 4] = b"PK\x01\x02";
const LOCAL_SIGNATURE: &[u8; 4] = b"PK\x03\x04";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveError {
    Invalid,
    LimitExceeded,
}

pub fn validate_epub(path: &Path) -> Result<(), ArchiveError> {
    let mut file = File::open(path).map_err(|_| ArchiveError::Invalid)?;
    let archive_size = file.metadata().map_err(|_| ArchiveError::Invalid)?.len();
    if archive_size > MAX_EPUB_ARCHIVE_BYTES {
        return Err(ArchiveError::LimitExceeded);
    }
    if archive_size < 22 {
        return Err(ArchiveError::Invalid);
    }
    let tail_length = archive_size.min(65_557) as usize;
    file.seek(SeekFrom::End(-(tail_length as i64)))
        .map_err(|_| ArchiveError::Invalid)?;
    let mut tail = vec![0; tail_length];
    file.read_exact(&mut tail)
        .map_err(|_| ArchiveError::Invalid)?;
    let eocd_index = tail
        .windows(4)
        .rposition(|window| window == EOCD_SIGNATURE)
        .ok_or(ArchiveError::Invalid)?;
    if eocd_index + 22 > tail.len() {
        return Err(ArchiveError::Invalid);
    }
    let eocd = &tail[eocd_index..];
    let comment_length = read_u16(eocd, 20)? as usize;
    if eocd_index + 22 + comment_length != tail.len() {
        return Err(ArchiveError::Invalid);
    }
    if read_u16(eocd, 4)? != 0 || read_u16(eocd, 6)? != 0 {
        return Err(ArchiveError::Invalid);
    }
    let disk_entries = read_u16(eocd, 8)?;
    let total_entries = read_u16(eocd, 10)?;
    if total_entries == 0 || disk_entries != total_entries || total_entries == u16::MAX {
        return Err(ArchiveError::Invalid);
    }
    if total_entries > MAX_EPUB_ENTRIES {
        return Err(ArchiveError::LimitExceeded);
    }
    let central_size = read_u32(eocd, 12)?;
    let central_offset = read_u32(eocd, 16)?;
    if central_size == u32::MAX || central_offset == u32::MAX {
        return Err(ArchiveError::Invalid);
    }
    if central_size > MAX_CENTRAL_DIRECTORY_BYTES {
        return Err(ArchiveError::LimitExceeded);
    }
    let eocd_offset = archive_size - tail_length as u64 + eocd_index as u64;
    let central_end = central_offset as u64 + central_size as u64;
    if central_end > eocd_offset || central_end > archive_size {
        return Err(ArchiveError::Invalid);
    }
    file.seek(SeekFrom::Start(central_offset as u64))
        .map_err(|_| ArchiveError::Invalid)?;
    let mut central = vec![0; central_size as usize];
    file.read_exact(&mut central)
        .map_err(|_| ArchiveError::Invalid)?;

    let mut offset = 0usize;
    let mut total_uncompressed = 0u64;
    for _ in 0..total_entries {
        if central.get(offset..offset + 4) != Some(CENTRAL_SIGNATURE) {
            return Err(ArchiveError::Invalid);
        }
        let header = central
            .get(offset..offset + 46)
            .ok_or(ArchiveError::Invalid)?;
        let flags = read_u16(header, 8)?;
        let compression = read_u16(header, 10)?;
        let compressed_size = read_u32(header, 20)?;
        let uncompressed_size = read_u32(header, 24)?;
        let name_length = read_u16(header, 28)? as usize;
        let extra_length = read_u16(header, 30)? as usize;
        let file_comment_length = read_u16(header, 32)? as usize;
        let disk_start = read_u16(header, 34)?;
        let external_attributes = read_u32(header, 38)?;
        let local_header_offset = read_u32(header, 42)?;
        if flags & 0x0001 != 0 || disk_start != 0 || !matches!(compression, 0 | 8) {
            return Err(ArchiveError::Invalid);
        }
        if compressed_size == u32::MAX
            || uncompressed_size == u32::MAX
            || local_header_offset == u32::MAX
        {
            return Err(ArchiveError::Invalid);
        }
        if uncompressed_size as u64 > MAX_EPUB_ENTRY_UNCOMPRESSED_BYTES {
            return Err(ArchiveError::LimitExceeded);
        }
        total_uncompressed = total_uncompressed
            .checked_add(uncompressed_size as u64)
            .ok_or(ArchiveError::LimitExceeded)?;
        if total_uncompressed > MAX_EPUB_TOTAL_UNCOMPRESSED_BYTES {
            return Err(ArchiveError::LimitExceeded);
        }
        let record_length = 46usize
            .checked_add(name_length)
            .and_then(|length| length.checked_add(extra_length))
            .and_then(|length| length.checked_add(file_comment_length))
            .ok_or(ArchiveError::Invalid)?;
        let record = central
            .get(offset..offset + record_length)
            .ok_or(ArchiveError::Invalid)?;
        validate_entry_name(&record[46..46 + name_length])?;
        let unix_mode = (external_attributes >> 16) as u16;
        if unix_mode & 0xF000 == 0xA000 {
            return Err(ArchiveError::Invalid);
        }
        validate_local_entry(
            &mut file,
            local_header_offset as u64,
            central_offset as u64,
            LocalEntryExpectation {
                compressed_size: compressed_size as u64,
                name: &record[46..46 + name_length],
                flags,
                compression,
                uncompressed_size,
            },
        )?;
        offset += record_length;
    }
    if offset != central.len() {
        return Err(ArchiveError::Invalid);
    }
    Ok(())
}

struct LocalEntryExpectation<'a> {
    compressed_size: u64,
    name: &'a [u8],
    flags: u16,
    compression: u16,
    uncompressed_size: u32,
}

fn validate_local_entry(
    file: &mut File,
    local_offset: u64,
    central_offset: u64,
    expected: LocalEntryExpectation<'_>,
) -> Result<(), ArchiveError> {
    if local_offset
        .checked_add(30)
        .is_none_or(|end| end > central_offset)
    {
        return Err(ArchiveError::Invalid);
    }
    file.seek(SeekFrom::Start(local_offset))
        .map_err(|_| ArchiveError::Invalid)?;
    let mut header = [0; 30];
    file.read_exact(&mut header)
        .map_err(|_| ArchiveError::Invalid)?;
    if &header[0..4] != LOCAL_SIGNATURE {
        return Err(ArchiveError::Invalid);
    }
    let name_length = read_u16(&header, 26)? as u64;
    let extra_length = read_u16(&header, 28)? as u64;
    if name_length as usize != expected.name.len()
        || expected.flags != read_u16(&header, 6)?
        || expected.compression != read_u16(&header, 8)?
    {
        return Err(ArchiveError::Invalid);
    }
    let mut local_name = vec![0; name_length as usize];
    file.read_exact(&mut local_name)
        .map_err(|_| ArchiveError::Invalid)?;
    if local_name != expected.name {
        return Err(ArchiveError::Invalid);
    }
    if expected.flags & 0x0008 == 0
        && (expected.compressed_size != read_u32(&header, 18)? as u64
            || expected.uncompressed_size != read_u32(&header, 22)?)
    {
        return Err(ArchiveError::Invalid);
    }
    let data_start = local_offset
        .checked_add(30)
        .and_then(|value| value.checked_add(name_length))
        .and_then(|value| value.checked_add(extra_length))
        .ok_or(ArchiveError::Invalid)?;
    if data_start
        .checked_add(expected.compressed_size)
        .is_none_or(|data_end| data_end > central_offset)
    {
        return Err(ArchiveError::Invalid);
    }
    Ok(())
}

fn validate_entry_name(bytes: &[u8]) -> Result<(), ArchiveError> {
    let name = std::str::from_utf8(bytes).map_err(|_| ArchiveError::Invalid)?;
    let trimmed = name.strip_suffix('/').unwrap_or(name);
    if name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name.contains(':')
        || name.chars().any(char::is_control)
        || trimmed.is_empty()
        || trimmed
            .split('/')
            .any(|part| part.is_empty() || part == ".." || part == ".")
    {
        return Err(ArchiveError::Invalid);
    }
    Ok(())
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, ArchiveError> {
    let value = bytes.get(offset..offset + 2).ok_or(ArchiveError::Invalid)?;
    Ok(u16::from_le_bytes([value[0], value[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, ArchiveError> {
    let value = bytes.get(offset..offset + 4).ok_or(ArchiveError::Invalid)?;
    Ok(u32::from_le_bytes([value[0], value[1], value[2], value[3]]))
}

#[cfg(test)]
mod tests {
    use super::{validate_entry_name, validate_epub, ArchiveError};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestFile(PathBuf);

    impl TestFile {
        fn new() -> Self {
            let id = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            Self(std::env::temp_dir().join(format!("tworkspace-zip-test-{id}.epub")))
        }
    }

    impl Drop for TestFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn tiny_stored_zip(name: &[u8], data: &[u8]) -> Vec<u8> {
        let mut zip = Vec::new();
        let local_offset = 0u32;
        zip.extend_from_slice(b"PK\x03\x04");
        zip.extend_from_slice(&20u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&[0; 4]);
        zip.extend_from_slice(&0u32.to_le_bytes());
        zip.extend_from_slice(&(data.len() as u32).to_le_bytes());
        zip.extend_from_slice(&(data.len() as u32).to_le_bytes());
        zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(name);
        zip.extend_from_slice(data);
        let central_offset = zip.len() as u32;
        zip.extend_from_slice(b"PK\x01\x02");
        zip.extend_from_slice(&20u16.to_le_bytes());
        zip.extend_from_slice(&20u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&[0; 4]);
        zip.extend_from_slice(&0u32.to_le_bytes());
        zip.extend_from_slice(&(data.len() as u32).to_le_bytes());
        zip.extend_from_slice(&(data.len() as u32).to_le_bytes());
        zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u32.to_le_bytes());
        zip.extend_from_slice(&local_offset.to_le_bytes());
        zip.extend_from_slice(name);
        let central_size = zip.len() as u32 - central_offset;
        zip.extend_from_slice(b"PK\x05\x06");
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&1u16.to_le_bytes());
        zip.extend_from_slice(&1u16.to_le_bytes());
        zip.extend_from_slice(&central_size.to_le_bytes());
        zip.extend_from_slice(&central_offset.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip
    }

    #[test]
    fn rejects_zip_slip_and_absolute_archive_paths() {
        assert_eq!(
            validate_entry_name(b"../outside.txt"),
            Err(ArchiveError::Invalid)
        );
        assert_eq!(
            validate_entry_name(b"/outside.txt"),
            Err(ArchiveError::Invalid)
        );
        assert_eq!(validate_entry_name(b"safe/chapter.xhtml"), Ok(()));
    }

    #[test]
    fn accepts_a_valid_small_zip_and_rejects_zip_slip_entries() {
        let file = TestFile::new();
        fs::write(
            &file.0,
            tiny_stored_zip(b"mimetype", b"application/epub+zip"),
        )
        .unwrap();
        assert_eq!(validate_epub(&file.0), Ok(()));
        fs::write(&file.0, tiny_stored_zip(b"../outside", b"bad")).unwrap();
        assert_eq!(validate_epub(&file.0), Err(ArchiveError::Invalid));
    }
}

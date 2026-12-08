//! Bounded reads and atomic writes shared by the writer and the op-log.

use std::io::{Read, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::contract::CoreError;

/// Largest `.fig` document (or snapshot) the writer will read or produce.
pub(crate) const MAX_FIG_BYTES: u64 = 64 * 1024 * 1024;

/// Reads a whole file, failing closed when it is larger than `limit` bytes.
pub(crate) fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, CoreError> {
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > limit {
        return Err(CoreError::Fig(open_pencil_fig::Error::TooLarge));
    }
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(CoreError::Fig(open_pencil_fig::Error::TooLarge));
    }
    Ok(bytes)
}

/// Writes `bytes` to a sibling temp file, then renames it over `target`.
pub(crate) fn atomic_write(target: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("document");
    let temp = target.with_file_name(format!(".{file_name}.{}.{nonce}.tmp", std::process::id()));

    if let Err(err) = write_then_rename(&temp, target, bytes) {
        let _ = std::fs::remove_file(&temp);
        return Err(CoreError::Io(err));
    }
    Ok(())
}

fn write_then_rename(temp: &Path, target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(temp, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn scratch(name: &str) -> Result<std::path::PathBuf, std::io::Error> {
        let dir = std::env::temp_dir().join(format!(
            "open-pencil-writer-io-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    #[test]
    fn atomic_write_replaces_content_and_leaves_no_temp_files() -> TestResult {
        let dir = scratch("atomic")?;
        let target = dir.join("nested").join("doc.fig");
        atomic_write(&target, b"first")?;
        atomic_write(&target, b"second")?;
        assert_eq!(std::fs::read(&target)?, b"second");
        let leftovers = std::fs::read_dir(dir.join("nested"))?.count();
        assert_eq!(leftovers, 1);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn bounded_read_rejects_oversized_files() -> TestResult {
        let dir = scratch("bounded")?;
        let target = dir.join("big.bin");
        std::fs::write(&target, vec![7u8; 33])?;
        assert_eq!(read_bounded(&target, 33)?.len(), 33);
        assert!(matches!(
            read_bounded(&target, 32),
            Err(CoreError::Fig(open_pencil_fig::Error::TooLarge))
        ));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}

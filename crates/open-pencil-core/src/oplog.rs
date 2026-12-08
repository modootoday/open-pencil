use std::path::Path;

use sha2::{Digest, Sha256};

use crate::contract::{CoreError, OpLogActionReport, OpLogEntry};
use crate::safe_root::SafeRoot;

/// Computes the deterministic SHA-256 hex digest of raw document bytes for op-log tracking.
#[must_use]
pub fn snapshot_digest_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{byte:02x}"));
    }
    out
}

/// Lists persisted `.openpencil/oplog/<doc-hash>/` entries for a document.
pub fn list_oplog_entries(safe_root: &SafeRoot, path: &Path) -> Result<Vec<OpLogEntry>, CoreError> {
    let _ = (safe_root, path);
    Err(CoreError::NotImplemented("oplog::list_oplog_entries"))
}

/// Reverts the latest active `.openpencil/oplog/` snapshot onto the target document.
pub fn undo_fig_oplog(safe_root: &SafeRoot, path: &Path) -> Result<OpLogActionReport, CoreError> {
    let _ = (safe_root, path);
    Err(CoreError::NotImplemented("oplog::undo_fig_oplog"))
}

/// Re-applies the latest reverted `.openpencil/oplog/` snapshot onto the target document.
pub fn redo_fig_oplog(safe_root: &SafeRoot, path: &Path) -> Result<OpLogActionReport, CoreError> {
    let _ = (safe_root, path);
    Err(CoreError::NotImplemented("oplog::redo_fig_oplog"))
}

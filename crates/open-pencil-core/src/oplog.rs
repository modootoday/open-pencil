//! Deterministic before/after snapshot journal under `<root>/.openpencil/oplog/<doc-hash>/`.
//!
//! Every recorded mutation stores the full document bytes from before and after the change
//! plus a `journal.json` index. `undo` and `redo` swap the document with the matching snapshot
//! only when the document on disk still equals the state the journal expects, so edits made
//! outside the journal are never overwritten silently.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::contract::{CoreError, OpLogActionReport, OpLogEntry};
use crate::safe_root::SafeRoot;
use crate::writer::io::{MAX_FIG_BYTES, atomic_write, read_bounded};

const JOURNAL_FILE: &str = "journal.json";
const JOURNAL_VERSION: u32 = 1;
const MAX_JOURNAL_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// Per-document cap on retained entries; the oldest entries are evicted first.
const MAX_ENTRIES: usize = 64;
/// Per-document cap on retained snapshot bytes (newest entry is always kept).
const MAX_SNAPSHOT_BYTES: u64 = 256 * 1024 * 1024;
const DOC_HASH_HEX_LEN: usize = 16;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
struct JournalEntry {
    id: String,
    timestamp_unix: u64,
    action: String,
    summary: String,
    before_sha256: String,
    after_sha256: String,
    before_len: u64,
    after_len: u64,
    reverted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Journal {
    version: u32,
    document: String,
    next_seq: u64,
    entries: Vec<JournalEntry>,
}

/// Locations of one document's journal inside the workspace root.
struct Store {
    dir: PathBuf,
    document: PathBuf,
    relative: String,
}

fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_entry_id(text: &str) -> bool {
    text.strip_prefix("op-")
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

fn corrupt(reason: &str) -> CoreError {
    CoreError::InvalidPatch(format!("op-log journal is corrupt: {reason}"))
}

impl Store {
    fn open(safe_root: &SafeRoot, path: &Path) -> Result<Self, CoreError> {
        let document = safe_root.resolve(path)?;
        let relative_path = document
            .strip_prefix(safe_root.root())
            .map_err(|_| CoreError::PathOutsideRoot(path.to_path_buf()))?;
        let relative = relative_path
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        if relative.is_empty() {
            return Err(CoreError::PathOutsideRoot(path.to_path_buf()));
        }
        let hash = snapshot_digest_hex(relative.as_bytes());
        let dir = safe_root.resolve(
            &safe_root
                .root()
                .join(".openpencil")
                .join("oplog")
                .join(&hash[..DOC_HASH_HEX_LEN]),
        )?;
        Ok(Self {
            dir,
            document,
            relative,
        })
    }

    fn journal_path(&self) -> PathBuf {
        self.dir.join(JOURNAL_FILE)
    }

    fn snapshot_path(&self, id: &str, side: &str) -> PathBuf {
        self.dir.join(format!("{id}.{side}.fig"))
    }

    fn load(&self) -> Result<Journal, CoreError> {
        let path = self.journal_path();
        if !path.exists() {
            return Ok(Journal {
                version: JOURNAL_VERSION,
                document: self.relative.clone(),
                next_seq: 1,
                entries: Vec::new(),
            });
        }
        let raw = read_bounded(&path, MAX_JOURNAL_FILE_BYTES)?;
        let journal: Journal =
            serde_json::from_slice(&raw).map_err(|err| corrupt(&err.to_string()))?;
        if journal.version != JOURNAL_VERSION {
            return Err(corrupt("unsupported version"));
        }
        if journal.document != self.relative {
            return Err(corrupt("journal belongs to a different document"));
        }
        let mut seen_revert = false;
        for entry in &journal.entries {
            if !is_entry_id(&entry.id)
                || !is_sha256_hex(&entry.before_sha256)
                || !is_sha256_hex(&entry.after_sha256)
            {
                return Err(corrupt("malformed entry"));
            }
            if seen_revert && !entry.reverted {
                return Err(corrupt("reverted entries must trail active entries"));
            }
            seen_revert |= entry.reverted;
        }
        Ok(journal)
    }

    fn save(&self, journal: &Journal) -> Result<(), CoreError> {
        let encoded =
            serde_json::to_vec_pretty(journal).map_err(|err| corrupt(&err.to_string()))?;
        atomic_write(&self.journal_path(), &encoded)
    }

    fn remove_snapshots(&self, id: &str) {
        for side in ["before", "after"] {
            let _ = std::fs::remove_file(self.snapshot_path(id, side));
        }
    }

    fn read_snapshot(
        &self,
        id: &str,
        side: &str,
        expected_sha: &str,
    ) -> Result<Vec<u8>, CoreError> {
        let bytes = read_bounded(&self.snapshot_path(id, side), MAX_FIG_BYTES)?;
        if snapshot_digest_hex(&bytes) != expected_sha {
            return Err(corrupt("snapshot digest mismatch"));
        }
        Ok(bytes)
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Records a before/after pair for `path` and returns the new entry id.
///
/// Truncates any redo branch, then applies the retention caps.
pub(crate) fn record_entry(
    safe_root: &SafeRoot,
    path: &Path,
    before: &[u8],
    after: &[u8],
    action: &str,
    summary: &str,
) -> Result<String, CoreError> {
    let store = Store::open(safe_root, path)?;
    let mut journal = store.load()?;

    for stale in journal.entries.iter().filter(|entry| entry.reverted) {
        store.remove_snapshots(&stale.id);
    }
    journal.entries.retain(|entry| !entry.reverted);

    let id = format!("op-{:06}", journal.next_seq);
    journal.next_seq = journal.next_seq.saturating_add(1);
    atomic_write(&store.snapshot_path(&id, "before"), before)?;
    atomic_write(&store.snapshot_path(&id, "after"), after)?;
    journal.entries.push(JournalEntry {
        id: id.clone(),
        timestamp_unix: unix_now(),
        action: action.to_owned(),
        summary: summary.to_owned(),
        before_sha256: snapshot_digest_hex(before),
        after_sha256: snapshot_digest_hex(after),
        before_len: before.len() as u64,
        after_len: after.len() as u64,
        reverted: false,
    });

    loop {
        let total: u64 = journal
            .entries
            .iter()
            .map(|entry| entry.before_len.saturating_add(entry.after_len))
            .sum();
        let over_cap = journal.entries.len() > MAX_ENTRIES || total > MAX_SNAPSHOT_BYTES;
        if !over_cap || journal.entries.len() <= 1 {
            break;
        }
        let evicted = journal.entries.remove(0);
        store.remove_snapshots(&evicted.id);
    }

    if let Err(err) = store.save(&journal) {
        store.remove_snapshots(&id);
        return Err(err);
    }
    Ok(id)
}

/// Drops a just-recorded entry again when the document write that followed it failed.
pub(crate) fn discard_entry(safe_root: &SafeRoot, path: &Path, id: &str) -> Result<(), CoreError> {
    let store = Store::open(safe_root, path)?;
    let mut journal = store.load()?;
    journal.entries.retain(|entry| entry.id != id);
    store.remove_snapshots(id);
    store.save(&journal)
}

fn to_public(entry: &JournalEntry) -> OpLogEntry {
    OpLogEntry {
        id: entry.id.clone(),
        timestamp_unix: entry.timestamp_unix,
        action: entry.action.clone(),
        summary: entry.summary.clone(),
        snapshot_sha256: entry.before_sha256.clone(),
        reverted: entry.reverted,
    }
}

/// Lists persisted `.openpencil/oplog/<doc-hash>/` entries for a document.
pub fn list_oplog_entries(safe_root: &SafeRoot, path: &Path) -> Result<Vec<OpLogEntry>, CoreError> {
    let store = Store::open(safe_root, path)?;
    Ok(store.load()?.entries.iter().map(to_public).collect())
}

fn guard_current_state(
    store: &Store,
    expected_sha: &str,
    verb: &str,
) -> Result<Vec<u8>, CoreError> {
    let current = read_bounded(&store.document, MAX_FIG_BYTES)?;
    if snapshot_digest_hex(&current) != expected_sha {
        return Err(CoreError::InvalidPatch(format!(
            "refusing to {verb}: `{}` changed since the last recorded operation",
            store.relative
        )));
    }
    Ok(current)
}

/// Reverts the latest active `.openpencil/oplog/` snapshot onto the target document.
pub fn undo_fig_oplog(safe_root: &SafeRoot, path: &Path) -> Result<OpLogActionReport, CoreError> {
    let store = Store::open(safe_root, path)?;
    let mut journal = store.load()?;
    let index = journal
        .entries
        .iter()
        .rposition(|entry| !entry.reverted)
        .ok_or_else(|| CoreError::NotFound(format!("nothing to undo for `{}`", store.relative)))?;
    let entry = journal.entries[index].clone();

    let current = guard_current_state(&store, &entry.after_sha256, "undo")?;
    let restored = store.read_snapshot(&entry.id, "before", &entry.before_sha256)?;
    atomic_write(&store.document, &restored)?;

    journal.entries[index].reverted = true;
    if let Err(err) = store.save(&journal) {
        let _ = atomic_write(&store.document, &current);
        return Err(err);
    }
    Ok(OpLogActionReport {
        action: "undo".to_owned(),
        entry_id: entry.id,
        target_path: store.document.display().to_string(),
        restored_bytes: restored.len(),
    })
}

/// Re-applies the latest reverted `.openpencil/oplog/` snapshot onto the target document.
pub fn redo_fig_oplog(safe_root: &SafeRoot, path: &Path) -> Result<OpLogActionReport, CoreError> {
    let store = Store::open(safe_root, path)?;
    let mut journal = store.load()?;
    let index = journal
        .entries
        .iter()
        .position(|entry| entry.reverted)
        .ok_or_else(|| CoreError::NotFound(format!("nothing to redo for `{}`", store.relative)))?;
    let entry = journal.entries[index].clone();

    let current = guard_current_state(&store, &entry.before_sha256, "redo")?;
    let restored = store.read_snapshot(&entry.id, "after", &entry.after_sha256)?;
    atomic_write(&store.document, &restored)?;

    journal.entries[index].reverted = false;
    if let Err(err) = store.save(&journal) {
        let _ = atomic_write(&store.document, &current);
        return Err(err);
    }
    Ok(OpLogActionReport {
        action: "redo".to_owned(),
        entry_id: entry.id,
        target_path: store.document.display().to_string(),
        restored_bytes: restored.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn workspace(name: &str) -> Result<(PathBuf, SafeRoot), Box<dyn std::error::Error>> {
        let dir =
            std::env::temp_dir().join(format!("open-pencil-oplog-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let root = SafeRoot::new(&dir)?;
        Ok((dir, root))
    }

    #[test]
    fn digest_is_stable_sha256() {
        assert_eq!(
            snapshot_digest_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn undo_and_redo_cycle_restores_exact_bytes() -> TestResult {
        let (dir, root) = workspace("cycle")?;
        let doc = dir.join("a.fig");
        std::fs::write(&doc, b"v1")?;
        record_entry(&root, Path::new("a.fig"), b"v1", b"v2", "mutate", "first")?;
        std::fs::write(&doc, b"v2")?;
        record_entry(&root, Path::new("a.fig"), b"v2", b"v3", "mutate", "second")?;
        std::fs::write(&doc, b"v3")?;

        let history = list_oplog_entries(&root, Path::new("a.fig"))?;
        assert_eq!(history.len(), 2);
        assert!(history.iter().all(|entry| !entry.reverted));
        assert_eq!(history[0].snapshot_sha256, snapshot_digest_hex(b"v1"));

        let undo = undo_fig_oplog(&root, Path::new("a.fig"))?;
        assert_eq!(undo.action, "undo");
        assert_eq!(std::fs::read(&doc)?, b"v2");
        undo_fig_oplog(&root, Path::new("a.fig"))?;
        assert_eq!(std::fs::read(&doc)?, b"v1");
        assert!(matches!(
            undo_fig_oplog(&root, Path::new("a.fig")),
            Err(CoreError::NotFound(_))
        ));

        let redo = redo_fig_oplog(&root, Path::new("a.fig"))?;
        assert_eq!(redo.action, "redo");
        assert_eq!(std::fs::read(&doc)?, b"v2");
        redo_fig_oplog(&root, Path::new("a.fig"))?;
        assert_eq!(std::fs::read(&doc)?, b"v3");
        assert!(matches!(
            redo_fig_oplog(&root, Path::new("a.fig")),
            Err(CoreError::NotFound(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn new_record_after_undo_drops_the_redo_branch() -> TestResult {
        let (dir, root) = workspace("branch")?;
        let doc = dir.join("b.fig");
        std::fs::write(&doc, b"one")?;
        record_entry(&root, Path::new("b.fig"), b"one", b"two", "mutate", "x")?;
        std::fs::write(&doc, b"two")?;
        undo_fig_oplog(&root, Path::new("b.fig"))?;
        record_entry(&root, Path::new("b.fig"), b"one", b"three", "mutate", "y")?;
        std::fs::write(&doc, b"three")?;
        let history = list_oplog_entries(&root, Path::new("b.fig"))?;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].summary, "y");
        assert!(matches!(
            redo_fig_oplog(&root, Path::new("b.fig")),
            Err(CoreError::NotFound(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn refuses_to_undo_when_document_changed_outside_the_journal() -> TestResult {
        let (dir, root) = workspace("diverged")?;
        let doc = dir.join("c.fig");
        std::fs::write(&doc, b"old")?;
        record_entry(&root, Path::new("c.fig"), b"old", b"new", "mutate", "z")?;
        std::fs::write(&doc, b"edited elsewhere")?;
        assert!(matches!(
            undo_fig_oplog(&root, Path::new("c.fig")),
            Err(CoreError::InvalidPatch(_))
        ));
        assert_eq!(std::fs::read(&doc)?, b"edited elsewhere");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn detects_tampered_snapshots_and_crafted_ids() -> TestResult {
        let (dir, root) = workspace("tamper")?;
        let doc = dir.join("d.fig");
        std::fs::write(&doc, b"base")?;
        let id = record_entry(&root, Path::new("d.fig"), b"base", b"next", "mutate", "t")?;
        std::fs::write(&doc, b"next")?;
        let store = Store::open(&root, Path::new("d.fig"))?;
        std::fs::write(store.snapshot_path(&id, "before"), b"forged")?;
        assert!(undo_fig_oplog(&root, Path::new("d.fig")).is_err());
        assert_eq!(std::fs::read(&doc)?, b"next");

        let mut journal = store.load()?;
        journal.entries[0].id = "../../escape".to_owned();
        std::fs::write(store.journal_path(), serde_json::to_vec(&journal)?)?;
        assert!(list_oplog_entries(&root, Path::new("d.fig")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn rejects_paths_outside_the_workspace_and_caps_history() -> TestResult {
        let (dir, root) = workspace("escape")?;
        assert!(matches!(
            list_oplog_entries(&root, Path::new("../outside.fig")),
            Err(CoreError::PathOutsideRoot(_))
        ));
        assert!(matches!(
            undo_fig_oplog(&root, Path::new("../outside.fig")),
            Err(CoreError::PathOutsideRoot(_))
        ));
        assert!(list_oplog_entries(&root, Path::new("none.fig"))?.is_empty());

        let doc = dir.join("e.fig");
        std::fs::write(&doc, b"x")?;
        for round in 0..(MAX_ENTRIES + 5) {
            let before = format!("s{round}");
            let after = format!("s{}", round + 1);
            record_entry(
                &root,
                Path::new("e.fig"),
                before.as_bytes(),
                after.as_bytes(),
                "mutate",
                "cap",
            )?;
        }
        let history = list_oplog_entries(&root, Path::new("e.fig"))?;
        assert_eq!(history.len(), MAX_ENTRIES);
        assert_eq!(history[0].id, "op-000006");
        let store = Store::open(&root, Path::new("e.fig"))?;
        assert!(!store.snapshot_path("op-000001", "before").exists());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}

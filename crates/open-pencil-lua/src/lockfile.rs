use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::contract::PluginError;

/// Versioned integrity manifest pinning `plugins/<name>/plugin.lua` SHA-256 checksums.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginLockfile {
    pub version: u32,
    pub plugins: Vec<PluginLockEntry>,
}

/// One pinned plugin manifest entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginLockEntry {
    pub name: String,
    pub path: String,
    pub sha256: String,
}

/// Verification summary returned by [`verify_lockfile`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockVerifyReport {
    pub lockfile_path: String,
    pub verified_count: usize,
    pub plugins: Vec<PluginLockEntry>,
}

fn sha256_normalized_hex(bytes: &[u8]) -> String {
    let mut normalized = Vec::with_capacity(bytes.len());
    let mut idx = 0usize;
    while idx < bytes.len() {
        if bytes[idx] == b'\r' && bytes.get(idx + 1) == Some(&b'\n') {
            normalized.push(b'\n');
            idx += 2;
        } else {
            normalized.push(bytes[idx]);
            idx += 1;
        }
    }
    let digest = Sha256::digest(&normalized);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

fn scan_plugin_entries(plugins_dir: &Path) -> Result<Vec<PluginLockEntry>, PluginError> {
    if !plugins_dir.is_dir() {
        return Err(PluginError::InvalidManifest(format!(
            "plugins directory not found: {}",
            plugins_dir.display()
        )));
    }

    let mut dirs: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(plugins_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            dirs.push(path);
        }
    }
    dirs.sort();

    let mut items = Vec::new();
    for dir in dirs {
        let manifest = dir.join("plugin.lua");
        if !manifest.is_file() {
            continue;
        }
        let dir_name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| PluginError::InvalidManifest("non-UTF8 plugin dir name".to_owned()))?;
        let bytes = std::fs::read(&manifest)?;
        let sha256 = sha256_normalized_hex(&bytes);
        items.push(PluginLockEntry {
            name: dir_name.to_owned(),
            path: format!("plugins/{dir_name}/plugin.lua"),
            sha256,
        });
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(items)
}

/// Computes a deterministic [`PluginLockfile`] from all `plugin.lua` manifests under `plugins_dir`.
pub fn generate_lockfile(plugins_dir: &Path) -> Result<PluginLockfile, PluginError> {
    let plugins = scan_plugin_entries(plugins_dir)?;
    Ok(PluginLockfile {
        version: 1,
        plugins,
    })
}

/// Writes `plugins.lock` JSON deterministically to `lock_path`.
pub fn write_lockfile(plugins_dir: &Path, lock_path: &Path) -> Result<PluginLockfile, PluginError> {
    let lockfile = generate_lockfile(plugins_dir)?;
    let mut rendered = serde_json::to_string_pretty(&lockfile)
        .map_err(|err| PluginError::InvalidManifest(format!("lockfile JSON error: {err}")))?;
    rendered.push('\n');
    std::fs::write(lock_path, rendered)?;
    Ok(lockfile)
}

/// Verifies `plugins_dir` against an existing `plugins.lock` file, failing closed on any drift.
pub fn verify_lockfile(
    plugins_dir: &Path,
    lock_path: &Path,
) -> Result<LockVerifyReport, PluginError> {
    let raw = std::fs::read_to_string(lock_path)?;
    let lockfile: PluginLockfile = serde_json::from_str(&raw).map_err(|err| {
        PluginError::LockfileMismatch(format!(
            "invalid lockfile JSON `{}`: {err}",
            lock_path.display()
        ))
    })?;
    if lockfile.version != 1 {
        return Err(PluginError::LockfileMismatch(format!(
            "unsupported lockfile version {} (expected 1)",
            lockfile.version
        )));
    }

    let actual_list = scan_plugin_entries(plugins_dir)?;
    let actual_map: BTreeMap<&str, &PluginLockEntry> = actual_list
        .iter()
        .map(|entry| (entry.name.as_str(), entry))
        .collect();
    let expected_map: BTreeMap<&str, &PluginLockEntry> = lockfile
        .plugins
        .iter()
        .map(|entry| (entry.name.as_str(), entry))
        .collect();

    for (name, expected) in &expected_map {
        let Some(actual) = actual_map.get(name) else {
            return Err(PluginError::LockfileMismatch(format!(
                "missing plugin `{name}` pinned at `{}`",
                expected.path
            )));
        };
        if actual.sha256 != expected.sha256 {
            return Err(PluginError::LockfileMismatch(format!(
                "SHA-256 mismatch for plugin `{name}` (expected {}, actual {})",
                expected.sha256, actual.sha256
            )));
        }
        if actual.path != expected.path {
            return Err(PluginError::LockfileMismatch(format!(
                "path mismatch for plugin `{name}` (expected `{}`, actual `{}`)",
                expected.path, actual.path
            )));
        }
    }

    for name in actual_map.keys() {
        if !expected_map.contains_key(name) {
            return Err(PluginError::LockfileMismatch(format!(
                "unpinned plugin `{name}` present in `{}`",
                plugins_dir.display()
            )));
        }
    }

    Ok(LockVerifyReport {
        lockfile_path: lock_path.display().to_string(),
        verified_count: lockfile.plugins.len(),
        plugins: lockfile.plugins,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_and_verifies_lockfile_and_detects_tampering() {
        let base =
            std::env::temp_dir().join(format!("open-pencil-lua-lock-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let plugins_dir = base.join("plugins");
        let alpha_dir = plugins_dir.join("alpha");
        std::fs::create_dir_all(&alpha_dir).unwrap();
        std::fs::write(
            alpha_dir.join("plugin.lua"),
            "return { name = 'alpha', version = '0.1.0', description = 'a' }\n",
        )
        .unwrap();

        let lock_path = base.join("plugins.lock");
        let written = write_lockfile(&plugins_dir, &lock_path).unwrap();
        assert_eq!(written.plugins.len(), 1);

        let report = verify_lockfile(&plugins_dir, &lock_path).unwrap();
        assert_eq!(report.verified_count, 1);

        // Tamper with plugin file -> fail closed.
        std::fs::write(
            alpha_dir.join("plugin.lua"),
            "return { name = 'alpha', version = '0.1.0', description = 'tampered' }\n",
        )
        .unwrap();
        let err = verify_lockfile(&plugins_dir, &lock_path).unwrap_err();
        assert!(matches!(err, PluginError::LockfileMismatch(_)));

        // Extra unpinned plugin -> fail closed.
        write_lockfile(&plugins_dir, &lock_path).unwrap();
        let beta_dir = plugins_dir.join("beta");
        std::fs::create_dir_all(&beta_dir).unwrap();
        std::fs::write(
            beta_dir.join("plugin.lua"),
            "return { name = 'beta', version = '0.1.0', description = 'b' }\n",
        )
        .unwrap();
        let extra_err = verify_lockfile(&plugins_dir, &lock_path).unwrap_err();
        assert!(matches!(extra_err, PluginError::LockfileMismatch(_)));

        let _ = std::fs::remove_dir_all(&base);
    }
}

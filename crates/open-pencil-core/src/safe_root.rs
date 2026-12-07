use std::path::{Component, Path, PathBuf};

use crate::contract::CoreError;

#[derive(Debug, Clone)]
pub struct SafeRoot {
    root: PathBuf,
}

impl SafeRoot {
    pub fn new(root: &Path) -> Result<Self, CoreError> {
        let canonical = std::fs::canonicalize(root)?;
        Ok(Self { root: canonical })
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn resolve(&self, candidate: &Path) -> Result<PathBuf, CoreError> {
        let mut normalized = if candidate.is_absolute() {
            PathBuf::new()
        } else {
            self.root.clone()
        };

        for component in candidate.components() {
            match component {
                Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
                Component::RootDir => normalized.push(component.as_os_str()),
                Component::CurDir => {}
                Component::ParentDir => {
                    if !normalized.pop() {
                        return Err(CoreError::PathOutsideRoot(candidate.to_path_buf()));
                    }
                }
                Component::Normal(part) => normalized.push(part),
            }
        }

        let mut probe = normalized;
        let mut tail = Vec::new();

        loop {
            if let Ok(meta) = std::fs::symlink_metadata(&probe)
                && meta.file_type().is_symlink()
            {
                let canon_link = std::fs::canonicalize(&probe)
                    .map_err(|_| CoreError::PathOutsideRoot(candidate.to_path_buf()))?;
                if !canon_link.starts_with(&self.root) {
                    return Err(CoreError::PathOutsideRoot(candidate.to_path_buf()));
                }
                let mut target = canon_link;
                for part in tail.into_iter().rev() {
                    target.push(part);
                }
                if !target.starts_with(&self.root) {
                    return Err(CoreError::PathOutsideRoot(candidate.to_path_buf()));
                }
                return Ok(target);
            }

            if probe.exists() {
                let canon_ancestor = std::fs::canonicalize(&probe)?;
                if !canon_ancestor.starts_with(&self.root) {
                    return Err(CoreError::PathOutsideRoot(candidate.to_path_buf()));
                }
                let mut target = canon_ancestor;
                for part in tail.into_iter().rev() {
                    target.push(part);
                }
                if !target.starts_with(&self.root) {
                    return Err(CoreError::PathOutsideRoot(candidate.to_path_buf()));
                }
                return Ok(target);
            }

            let Some(name) = probe.file_name().map(std::ffi::OsStr::to_os_string) else {
                return Err(CoreError::PathOutsideRoot(candidate.to_path_buf()));
            };
            tail.push(name);
            if !probe.pop() {
                return Err(CoreError::PathOutsideRoot(candidate.to_path_buf()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_contained_relative_path_and_rejects_escape() {
        let temp_base = std::env::temp_dir().join("open-pencil-core-safe-root-test");
        let _ = std::fs::remove_dir_all(&temp_base);
        let root_dir = temp_base.join("workspace");
        let outside_dir = temp_base.join("outside");
        std::fs::create_dir_all(&root_dir).unwrap();
        std::fs::create_dir_all(&outside_dir).unwrap();
        let inside_file = root_dir.join("sample.fig");
        let outside_file = outside_dir.join("secret.fig");
        std::fs::write(&inside_file, b"ok").unwrap();
        std::fs::write(&outside_file, b"no").unwrap();

        let safe = SafeRoot::new(&root_dir).unwrap();
        let resolved = safe.resolve(Path::new("sample.fig")).unwrap();
        assert_eq!(resolved, std::fs::canonicalize(&inside_file).unwrap());

        let nested_missing = safe.resolve(Path::new("nested/missing/file.fig")).unwrap();
        assert_eq!(
            nested_missing,
            safe.root().join("nested").join("missing").join("file.fig")
        );

        let err = safe
            .resolve(Path::new("../outside/secret.fig"))
            .unwrap_err();
        assert!(matches!(err, CoreError::PathOutsideRoot(_)));

        let outside_nested_err = safe
            .resolve(Path::new("../outside/no_such_dir/missing.fig"))
            .unwrap_err();
        assert!(matches!(outside_nested_err, CoreError::PathOutsideRoot(_)));

        let _ = std::fs::remove_dir_all(&temp_base);
    }

    #[cfg(windows)]
    #[test]
    fn rejects_windows_junction_with_missing_nested_tail() {
        let temp_base = std::env::temp_dir().join("open-pencil-core-safe-root-junction-test");
        let _ = std::fs::remove_dir_all(&temp_base);
        let root_dir = temp_base.join("workspace");
        let outside_dir = temp_base.join("outside");
        std::fs::create_dir_all(&root_dir).unwrap();
        std::fs::create_dir_all(&outside_dir).unwrap();

        let junction = root_dir.join("junc");
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&outside_dir)
            .output()
            .unwrap();
        assert!(status.status.success(), "mklink /J failed: {status:?}");

        let safe = SafeRoot::new(&root_dir).unwrap();
        let err = safe
            .resolve(Path::new("junc/no_such_dir/missing.fig"))
            .unwrap_err();
        assert!(matches!(err, CoreError::PathOutsideRoot(_)));

        let _ = std::fs::remove_dir_all(&temp_base);
    }
}

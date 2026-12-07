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

        let target = if normalized.exists() {
            std::fs::canonicalize(&normalized)?
        } else if let Some(parent) = normalized.parent()
            && parent.exists()
        {
            let canon_parent = std::fs::canonicalize(parent)?;
            let name = normalized
                .file_name()
                .ok_or_else(|| CoreError::PathOutsideRoot(candidate.to_path_buf()))?;
            canon_parent.join(name)
        } else {
            normalized
        };

        if !target.starts_with(&self.root) {
            return Err(CoreError::PathOutsideRoot(candidate.to_path_buf()));
        }
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_contained_relative_path_and_rejects_escape() {
        let temp_base = std::env::temp_dir().join("op-core-safe-root-test");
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

        let err = safe
            .resolve(Path::new("../outside/secret.fig"))
            .unwrap_err();
        assert!(matches!(err, CoreError::PathOutsideRoot(_)));

        let _ = std::fs::remove_dir_all(&temp_base);
    }
}

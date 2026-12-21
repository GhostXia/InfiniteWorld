use std::path::{Component, Path, PathBuf};

use xingshu_core::{CoreError, ErrorCode};

/// Resolve a relative resource path inside `root`, rejecting absolute paths,
/// parent traversal (`..`), and symlink/junction escapes outside `root` (E21).
pub fn resolve_under_root(root: &Path, relative: &Path) -> Result<PathBuf, CoreError> {
    if relative.is_absolute() {
        return Err(CoreError::new(
            ErrorCode::PathEscape,
            "absolute resource paths are forbidden",
        ));
    }
    for comp in relative.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(CoreError::new(
                    ErrorCode::PathEscape,
                    format!("path escape component rejected: {}", relative.display()),
                ));
            }
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    let canon_root = root.canonicalize().map_err(|e| {
        CoreError::new(
            ErrorCode::InvalidInput,
            format!("cannot canonicalize root {}: {}", root.display(), e),
        )
    })?;
    let candidate = canon_root.join(relative);
    let canon_candidate = candidate.canonicalize().map_err(|e| {
        CoreError::new(
            ErrorCode::InvalidInput,
            format!("cannot canonicalize resource {}: {}", relative.display(), e),
        )
    })?;
    if !canon_candidate.starts_with(&canon_root) {
        return Err(CoreError::new(
            ErrorCode::PathEscape,
            format!("resolved path escapes root: {}", relative.display()),
        ));
    }
    Ok(canon_candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn e21_rejects_parent_traversal_and_absolute_paths() {
        let root = Path::new(".");
        assert!(resolve_under_root(root, Path::new("../AGENTS.md")).is_err());
        assert!(resolve_under_root(root, Path::new("src/../../Cargo.toml")).is_err());
        assert!(resolve_under_root(root, Path::new("/etc/passwd")).is_err());
        assert!(resolve_under_root(root, Path::new("Cargo.toml")).is_ok());
    }
}

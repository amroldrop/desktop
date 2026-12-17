use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::error::DropLinkError;
use crate::types::SyncManifestFileEntry;

const MAX_MANIFEST_ENTRIES: usize = 20_000;

/// Scans a local target directory recursively (skipping symlinks) to produce a compact
/// file manifest so a connected Android device can diff its folder and only upload missing
/// or changed files.
pub fn scan_local_dir_manifest(root: &Path) -> Result<Vec<SyncManifestFileEntry>, DropLinkError> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    if !root.is_dir() {
        return Err(DropLinkError::BadRequest(format!(
            "Sync target path is not a directory: {}",
            root.display()
        )));
    }

    let mut entries = Vec::new();
    let mut stack: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), String::new())];

    while let Some((dir, prefix)) = stack.pop() {
        let read_dir = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for item in read_dir.flatten() {
            if entries.len() >= MAX_MANIFEST_ENTRIES {
                break;
            }
            let meta = match std::fs::symlink_metadata(item.path()) {
                Ok(m) => m,
                Err(_) => continue,
            };
            // Never follow symlinks to prevent directory escape.
            if meta.file_type().is_symlink() {
                continue;
            }
            let name = item.file_name().to_string_lossy().to_string();
            if name.ends_with(".part") {
                continue;
            }
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };

            if meta.is_dir() {
                stack.push((item.path(), rel));
            } else if meta.is_file() {
                let modified_at = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                entries.push(SyncManifestFileEntry {
                    relative_path: rel,
                    file_size: meta.len(),
                    modified_at,
                });
            }
        }
    }

    entries.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::scan_local_dir_manifest;

    #[test]
    fn scans_nested_files_and_skips_part_files() {
        let tmp = tempfile::tempdir().unwrap();
        let sub = tmp.path().join("2026");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(tmp.path().join("a.jpg"), b"hello").unwrap();
        std::fs::write(sub.join("b.mp4"), b"1234567890").unwrap();
        std::fs::write(tmp.path().join("incomplete.part"), b"partial").unwrap();

        let manifest = scan_local_dir_manifest(tmp.path()).unwrap();
        assert_eq!(manifest.len(), 2);
        assert_eq!(manifest[0].relative_path, "2026/b.mp4");
        assert_eq!(manifest[0].file_size, 10);
        assert_eq!(manifest[1].relative_path, "a.jpg");
        assert_eq!(manifest[1].file_size, 5);
    }
}

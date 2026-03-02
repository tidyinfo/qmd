//! File scanning and ingestion pipeline.
//!
//! Provides `.gitignore`-aware directory traversal via the `ignore` crate,
//! incremental update (mtime + hash comparison), and bulk insertion into
//! the [`Store`].

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ignore::WalkBuilder;

use crate::error::Result;
use crate::store::Store;

/// A file found during a scan, ready for indexing.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ScannedFile {
    /// Absolute path on disk.
    pub abs_path: PathBuf,
    /// Relative path within the collection root.
    pub rel_path: String,
    /// File modification time (Unix seconds).
    pub mtime: f64,
}

/// Scan a directory for files matching `glob_pattern`, respecting `.gitignore`.
///
/// Uses the [`ignore`] crate which automatically honours `.gitignore`,
/// `.ignore`, `.git/info/exclude`, and global excludes.
///
/// # Errors
///
/// Returns an error if the root path cannot be read.
pub fn scan_directory(root: &Path, glob_pattern: &str) -> Result<Vec<ScannedFile>> {
    let matcher = build_glob_matcher(glob_pattern);

    let mut files = Vec::new();
    let walker = WalkBuilder::new(root)
        .hidden(false) // include dot-files but still respect .gitignore
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .ignore(true)
        .follow_links(false)
        .build();

    for entry in walker {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };

        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        // Apply glob pattern filter.
        let rel = match path.strip_prefix(root) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");

        if !matches_glob(&matcher, &rel_str, glob_pattern) {
            continue;
        }

        let mtime = file_mtime(path);
        files.push(ScannedFile {
            abs_path: path.to_path_buf(),
            rel_path: rel_str,
            mtime,
        });
    }

    Ok(files)
}

/// Ingest a collection into the store with incremental updates.
///
/// - Scans for files matching `glob_pattern` (`.gitignore`-aware).
/// - Skips files whose content hash is unchanged.
/// - Deactivates files that have been removed from disk.
/// - Returns `(added, updated, removed)` counts.
///
/// # Errors
///
/// Returns an error if the database operations fail.
pub fn ingest_collection(
    store: &Store,
    collection: &str,
    root: &Path,
    glob_pattern: &str,
) -> Result<(usize, usize, usize)> {
    let now = humantime::format_rfc3339_seconds(SystemTime::now()).to_string();
    let scanned = scan_directory(root, glob_pattern)?;

    let mut added = 0usize;
    let mut updated = 0usize;

    for file in &scanned {
        let content = match std::fs::read_to_string(&file.abs_path) {
            Ok(c) => c,
            Err(_) => continue, // skip unreadable files (binary, etc.)
        };

        let hash = Store::hash_content(&content);
        let title = Store::extract_title(&content, &file.rel_path);

        match store.find_active_document(collection, &file.rel_path)? {
            Some(existing) if existing.hash == hash => {
                // Content unchanged — skip.
            }
            Some(existing) => {
                // Content changed — update.
                store.insert_content(&hash, &content, &now)?;
                store.update_document(existing.id, &title, &hash, &now)?;
                updated += 1;
            }
            None => {
                // New file — insert.
                store.insert_content(&hash, &content, &now)?;
                store.insert_document(collection, &file.rel_path, &title, &hash, &now, &now)?;
                added += 1;
            }
        }
    }

    // Deactivate files that were removed from disk.
    let active_paths = store.get_active_document_paths(collection)?;
    let scanned_set: std::collections::HashSet<&str> =
        scanned.iter().map(|f| f.rel_path.as_str()).collect();

    let mut removed = 0usize;
    for path in &active_paths {
        if !scanned_set.contains(path.as_str()) {
            store.deactivate_document(collection, path)?;
            removed += 1;
        }
    }

    Ok((added, updated, removed))
}

/// Get file mtime as Unix seconds float (0.0 on error).
fn file_mtime(path: &Path) -> f64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .and_then(|t| {
            t.duration_since(SystemTime::UNIX_EPOCH)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))
        })
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Glob pattern matcher using the `glob` crate.
enum GlobMatcher {
    Pattern(glob::Pattern),
    Any,
}

fn build_glob_matcher(pattern: &str) -> GlobMatcher {
    if pattern == "**/*" || pattern.is_empty() {
        return GlobMatcher::Any;
    }
    match glob::Pattern::new(pattern) {
        Ok(p) => GlobMatcher::Pattern(p),
        Err(_) => GlobMatcher::Any,
    }
}

fn matches_glob(matcher: &GlobMatcher, rel_path: &str, _raw_pattern: &str) -> bool {
    match matcher {
        GlobMatcher::Any => true,
        GlobMatcher::Pattern(p) => {
            // Match against the filename alone OR the full relative path.
            p.matches(rel_path)
                || std::path::Path::new(rel_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|name| p.matches(name))
        }
    }
}

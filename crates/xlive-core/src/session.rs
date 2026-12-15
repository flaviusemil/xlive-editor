//! Session and library model: turn an `X_LIVE/<id>/` folder into a typed
//! [`Session`], and enumerate all sessions on a card.

use crate::error::{Error, Result};
use crate::selog::SeLog;
use crate::time::Timestamp;
use crate::variant::Variant;
use crate::wav::{self, WavInfo};
use std::fs::File;
use std::path::{Path, PathBuf};

/// One `.WAV` chunk file belonging to a session.
#[derive(Debug, Clone)]
pub struct Take {
    /// 1-based chunk index (matches the hex filename, e.g. `00000001.WAV`).
    pub index: u32,
    pub path: PathBuf,
    /// Size of the file on disk, in bytes.
    pub file_size: u64,
    /// Interleaved 32-bit sample count declared for this take in `SE_LOG`.
    pub declared_samples: u32,
}

/// A fully resolved X-Live session: its log, decoded timestamp, and take files.
#[derive(Debug, Clone)]
pub struct Session {
    pub path: PathBuf,
    pub folder_name: String,
    pub timestamp: Timestamp,
    pub variant: Variant,
    pub selog: SeLog,
    pub takes: Vec<Take>,
}

impl Session {
    /// Open and parse the session rooted at `folder`.
    pub fn open(folder: impl AsRef<Path>) -> Result<Session> {
        let folder = folder.as_ref();
        let folder_name = folder
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| Error::NotASession(folder.to_path_buf()))?
            .to_string();

        let selog_path = find_child_ci(folder, "SE_LOG.BIN")
            .ok_or_else(|| Error::NotASession(folder.to_path_buf()))?;
        let buf = std::fs::read(&selog_path).map_err(|e| Error::io(&selog_path, e))?;
        let selog = SeLog::parse(&buf, &selog_path)?;

        let timestamp = Timestamp::from_raw(selog.session_id);
        let variant = Variant::infer(selog.channels, selog.sample_rate);

        // Resolve each declared take to its file (1-based, 8-hex-digit name).
        let mut takes = Vec::with_capacity(selog.take_count as usize);
        for i in 0..selog.take_count {
            let index = i + 1;
            let name = format!("{index:08X}.WAV");
            let path = find_child_ci(folder, &name)
                .unwrap_or_else(|| folder.join(&name));
            let file_size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            takes.push(Take {
                index,
                path,
                file_size,
                declared_samples: *selog.take_sizes.get(i as usize).unwrap_or(&0),
            });
        }

        Ok(Session {
            path: folder.to_path_buf(),
            folder_name,
            timestamp,
            variant,
            selog,
            takes,
        })
    }

    /// Read the WAV header of a take (skipping `JUNK` to find `data`).
    pub fn take_header(&self, take: &Take) -> Result<WavInfo> {
        let mut f = File::open(&take.path).map_err(|e| Error::io(&take.path, e))?;
        wav::read_header(&mut f, &take.path)
    }

    /// Channels declared in `SE_LOG`.
    pub fn channels(&self) -> u32 {
        self.selog.channels
    }

    /// Sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.selog.sample_rate
    }

    /// Duration in seconds.
    pub fn duration_secs(&self) -> f64 {
        self.selog.duration_secs()
    }
}

/// Enumerate every session under an `X_LIVE` directory, sorted by start time.
///
/// `dir` may be the `X_LIVE` folder itself or its parent (e.g. a card root).
pub fn list_sessions(dir: impl AsRef<Path>) -> Result<Vec<Session>> {
    let root = resolve_xlive_root(dir.as_ref());
    let entries = std::fs::read_dir(&root).map_err(|e| Error::io(&root, e))?;

    let mut sessions = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| Error::io(&root, e))?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        // Session folders are named with 8 hex digits.
        let is_session_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .map(|n| n.len() == 8 && n.chars().all(|c| c.is_ascii_hexdigit()))
            .unwrap_or(false);
        if !is_session_name {
            continue;
        }
        if find_child_ci(&path, "SE_LOG.BIN").is_none() {
            continue;
        }
        // Skip folders that fail to parse rather than aborting the whole listing.
        if let Ok(session) = Session::open(&path) {
            sessions.push(session);
        }
    }

    sessions.sort_by_key(|s| s.selog.session_id);
    Ok(sessions)
}

/// If `dir` directly contains an `X_LIVE` child, descend into it; otherwise
/// treat `dir` as the X_LIVE folder itself.
fn resolve_xlive_root(dir: &Path) -> PathBuf {
    if let Some(child) = find_child_ci(dir, "X_LIVE") {
        if child.is_dir() {
            return child;
        }
    }
    dir.to_path_buf()
}

/// Case-insensitive lookup of a direct child by name (cards are written with
/// uppercase names; Linux/macOS filesystems are case-sensitive).
fn find_child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.exists() {
        return Some(exact);
    }
    let target = name.to_ascii_lowercase();
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let p = e.path();
        match p.file_name().and_then(|s| s.to_str()) {
            Some(n) if n.to_ascii_lowercase() == target => Some(p),
            _ => None,
        }
    })
}

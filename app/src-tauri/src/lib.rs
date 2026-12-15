//! Tauri command layer for the X-Live Editor.
//!
//! Thin wrappers over `xlive-core`: the commands convert core types into
//! serializable DTOs for the Svelte frontend and map errors to strings.

use serde::{Deserialize, Serialize};
use std::path::{Component, Path};
use std::sync::Mutex;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{AppHandle, Emitter, State};
use xlive_core::audio::AudioEngine;
use xlive_core::Session;

/// Holds the playback engine for the currently-loaded session (if any).
struct AudioStore(Mutex<Option<AudioEngine>>);

/// Holds the filesystem watcher for the currently-open X_LIVE folder.
struct WatchStore(Mutex<Option<RecommendedWatcher>>);

/// The token of the most recently requested peak decode. A running scan checks
/// this and bails the moment it no longer matches its own token — so switching
/// sessions or leaving a project promptly stops a superseded scan instead of
/// letting it churn the (slow) card to completion. `0` ⇒ "cancel everything".
struct PeaksGen(std::sync::Arc<std::sync::atomic::AtomicU64>);

/// Frontend-facing summary of one session (a row in the session list).
#[derive(Serialize)]
struct SessionSummary {
    /// 8-hex-char folder name (the FAT-packed start time; immutable).
    folder_name: String,
    /// Decoded start time, e.g. "2026-03-29 16:47:34".
    started: String,
    channels: u32,
    sample_rate: u32,
    take_count: u32,
    marker_count: u32,
    /// Per-channel frame count.
    total_frames: u64,
    duration_secs: f64,
    /// Total size on disk of all take files, in bytes.
    total_bytes: u64,
    /// Storage label derived from the path (e.g. "D:" on Windows).
    card: String,
    /// Absolute path to the session folder.
    path: String,
}

impl From<&Session> for SessionSummary {
    fn from(s: &Session) -> Self {
        SessionSummary {
            folder_name: s.folder_name.clone(),
            started: s.timestamp.to_string(),
            channels: s.channels(),
            sample_rate: s.sample_rate(),
            take_count: s.selog.take_count,
            marker_count: s.selog.marker_count,
            total_frames: s.selog.total_len_frames,
            duration_secs: s.duration_secs(),
            total_bytes: s.takes.iter().map(|t| t.file_size).sum(),
            card: card_label(&s.path),
            path: s.path.display().to_string(),
        }
    }
}

/// Derive a short storage label from a session path (the drive prefix on
/// Windows, e.g. "D:"; a generic "SD" elsewhere).
fn card_label(path: &Path) -> String {
    for c in path.components() {
        if let Component::Prefix(p) = c {
            return p.as_os_str().to_string_lossy().into_owned();
        }
    }
    "SD".to_string()
}

/// Map a card/X_LIVE path to session summaries (errors propagated).
fn list_summaries(path: &str) -> Result<Vec<SessionSummary>, String> {
    let sessions = xlive_core::list_sessions(path).map_err(|e| e.to_string())?;
    Ok(sessions.iter().map(SessionSummary::from).collect())
}

/// List every session under a card root or `X_LIVE` folder.
///
/// Async + `spawn_blocking`: the directory walk + SE_LOG parse runs on a worker
/// thread so it never blocks the UI (sync commands run on the main thread).
#[tauri::command]
async fn list_sessions(path: String) -> Result<Vec<SessionSummary>, String> {
    tauri::async_runtime::spawn_blocking(move || list_summaries(&path))
        .await
        .map_err(|e| e.to_string())?
}

/// Per-channel signed min/max waveform overview for one session (−1..=1).
#[derive(Serialize)]
struct PeaksDto {
    channels: usize,
    columns: usize,
    global_max: f32,
    /// True when any half used the (representative) subsample strategy rather
    /// than an exact read — the UI uses this to schedule a background exact pass.
    approximate: bool,
    /// True when the scan bailed early because it was superseded (the active
    /// token moved past this one). The result is incomplete, so the UI must NOT
    /// apply or cache it — guards against caching a near-empty envelope.
    cancelled: bool,
    /// `min[channel][column]` / `max[channel][column]` — the envelope body.
    min: Vec<Vec<f32>>,
    max: Vec<Vec<f32>>,
}

/// Choose the peak-decode plan (worker count + read strategy) for the medium
/// holding `path`.
///
/// - **SSD/NVMe** is seek-free, so we subsample (read only bounded windows per
///   column — far less I/O, independent of session length) across several
///   parallel streams. Fast, at the cost of a representative-vs-exact envelope.
/// - **Removable / SD / HDD** is seek-bound, so we read one exact **sequential**
///   stream: several read-heads competing on one spindle would re-introduce the
///   very seeks that make these media slow.
fn scan_plan(path: &str) -> (usize, xlive_core::ScanMode) {
    let p = Path::new(path);
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut best: Option<(usize, bool, sysinfo::DiskKind)> = None;
    for d in disks.list() {
        let mp = d.mount_point();
        if p.starts_with(mp) {
            let len = mp.as_os_str().len();
            if best.map(|(l, _, _)| len > l).unwrap_or(true) {
                best = Some((len, d.is_removable(), d.kind()));
            }
        }
    }
    match best {
        // Seek-free → spread windows per column across parallel streams. 12 is
        // the sweet spot: ~2 s for a 2.5 h session and it already captures the
        // envelope (peaks + active/quiet sections). Measured: bumping to 64 was
        // 4× slower for a marginal coverage gain, since closing the last gap to
        // "exact" needs reading the whole file — not worth it for an overview.
        Some((_, false, sysinfo::DiskKind::SSD)) => {
            (4, xlive_core::ScanMode::Subsample { windows: 12, block_frames: 256 })
        }
        // Seek-bound (removable / SD / HDD) → ONE large contiguous window per
        // column. Measured: a ≥256 KiB read costs ~13 ms but a 32 KiB read ~110 ms,
        // so a big single read per column reads ~20% of the file in ~40 s vs a
        // ~97 s full scan, with no tiny-read penalty. One stream (no head thrash).
        // Representative, not exact — the UI upgrades it to exact in the
        // background (while idle) via `exact: true`.
        Some((_, _, _)) => (1, xlive_core::ScanMode::Subsample { windows: 1, block_frames: 2048 }),
        // Unknown mount → play safe: exact sequential, modest parallelism.
        None => (2, xlive_core::ScanMode::Sequential),
    }
}

/// A batch of freshly-decoded columns, streamed to the UI so the waveform
/// paints in left-to-right as the (slow) scan progresses. `ch_from` offsets the
/// rows into the global channel set (0 for a single card / the A half, the A
/// channel count for the linked B half). `token` ties the chunk to the load
/// that requested it, so a session switch can discard stale chunks.
#[derive(Serialize, Clone)]
struct PeaksChunk {
    token: u64,
    ch_from: usize,
    from: usize,
    min: Vec<Vec<f32>>,
    max: Vec<Vec<f32>>,
}

/// Determinate decode progress, tagged with the decode's token so a superseded
/// scan's late ticks don't move the current decode's bar.
#[derive(Serialize, Clone)]
struct PeaksProgress {
    token: u64,
    frac: f32,
}

/// Compute a `columns`-wide per-channel peak overview for a session folder.
/// When `link_path` is given (the partner half on another card), its channels
/// are appended → one 64-channel envelope. Streams completed columns via
/// `peaks-chunk` events (and a `peaks-progress` fraction) as it scans.
#[tauri::command]
async fn session_peaks(
    app: AppHandle,
    gen: State<'_, PeaksGen>,
    token: u64,
    path: String,
    columns: usize,
    link_path: Option<String>,
    // `exact`: force a sequential (exact) read of every half, overriding the
    // per-medium default — the UI's background "upgrade to exact" pass sets this.
    exact: bool,
) -> Result<PeaksDto, String> {
    // Register this as the active decode. Tokens are monotonic from the UI, and
    // we raise the shared slot with `fetch_max` (never lower it): a scan runs
    // only while it holds the highest token, and neither a late `cancel_peaks`
    // nor an out-of-order store can undercut a strictly-newer scan.
    let gen = gen.0.clone();
    gen.fetch_max(token, std::sync::atomic::Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || -> Result<PeaksDto, String> {
        let sa = Session::open(&path).map_err(|e| e.to_string())?;
        let sb = match &link_path {
            Some(lp) => Some(Session::open(lp).map_err(|e| e.to_string())?),
            None => None,
        };
        let sa_channels = sa.channels() as usize;

        // Progress denominator in columns (each half fills all `columns`).
        let grand_cols = (columns as u64) * if sb.is_some() { 2 } else { 1 };
        let done = std::sync::atomic::AtomicU64::new(0);
        let app2 = app.clone();

        // Forward one half's finalised columns to the UI, offset to global rows.
        // Returns whether to keep scanning (false once this decode is superseded).
        let emit = |ch_from: usize, from: usize, min: &[Vec<f32>], max: &[Vec<f32>]| -> bool {
            let ncols = min.first().map(|r| r.len()).unwrap_or(0) as u64;
            let _ = app2.emit(
                "peaks-chunk",
                PeaksChunk { token, ch_from, from, min: min.to_vec(), max: max.to_vec() },
            );
            let d = done.fetch_add(ncols, std::sync::atomic::Ordering::Relaxed) + ncols;
            let frac = (d as f64 / grand_cols as f64).min(1.0) as f32;
            let _ = app2.emit("peaks-progress", PeaksProgress { token, frac });
            gen.load(std::sync::atomic::Ordering::Relaxed) == token
        };
        // A half's columns land at row 0 (single / A) or after A's channels (B).
        let cb_a = |from: usize, min: &[Vec<f32>], max: &[Vec<f32>]| emit(0, from, min, max);
        let cb_a_ref: xlive_core::ProgressFn = &cb_a;

        // Per-medium plan, or forced exact (sequential) for the background pass.
        let plan = |p: &str| -> (usize, xlive_core::ScanMode) {
            let (t, m) = scan_plan(p);
            if exact { (t, xlive_core::ScanMode::Sequential) } else { (t, m) }
        };
        let is_approx = |m: xlive_core::ScanMode| matches!(m, xlive_core::ScanMode::Subsample { .. });

        let (ta, ma) = plan(&path);
        let mut approximate = is_approx(ma);
        let mut pk = match &sb {
            None => xlive_core::compute_peaks_progress(&sa, columns, ta, ma, cb_a_ref)
                .map_err(|e| e.to_string())?,
            Some(sb) => {
                let lp = link_path.as_deref().unwrap_or_default();
                let (tb, mb) = plan(lp);
                approximate |= is_approx(mb);
                let cb_b =
                    |from: usize, min: &[Vec<f32>], max: &[Vec<f32>]| emit(sa_channels, from, min, max);
                let cb_b_ref: xlive_core::ProgressFn = &cb_b;
                // Decode both halves CONCURRENTLY — different volumes, so this
                // overlaps rather than thrashing one card. Both feed one bar.
                let (a, b) = std::thread::scope(|sc| {
                    let h = sc.spawn(|| {
                        xlive_core::compute_peaks_progress(sb, columns, tb, mb, cb_b_ref)
                    });
                    let a = xlive_core::compute_peaks_progress(&sa, columns, ta, ma, cb_a_ref);
                    (a, h.join().expect("partner peaks thread panicked"))
                });
                let mut pk = a.map_err(|e| e.to_string())?;
                let pk2 = b.map_err(|e| e.to_string())?;
                pk.min.extend(pk2.min);
                pk.max.extend(pk2.max);
                pk.channels += pk2.channels;
                pk.global_max = pk.global_max.max(pk2.global_max);
                pk
            }
        };
        // If the active token moved past ours during the scan, it was superseded
        // and the envelope is incomplete — flag it so the UI discards it.
        let cancelled = gen.load(std::sync::atomic::Ordering::Relaxed) != token;
        // Settle the bar at 100% — but only if this decode is still the active
        // one (a superseded/cancelled scan must not touch the current bar).
        if !cancelled {
            let _ = app.emit("peaks-progress", PeaksProgress { token, frac: 1.0 });
        }
        Ok(PeaksDto {
            channels: pk.channels,
            columns: pk.columns,
            global_max: pk.global_max,
            approximate,
            cancelled,
            min: std::mem::take(&mut pk.min),
            max: std::mem::take(&mut pk.max),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Abandon any in-flight peak decode (e.g. on leaving a project or selecting a
/// cached session that issues no new scan). `token` is a fresh, monotonically
/// larger id from the UI: raising the active slot to it (via `fetch_max`) makes
/// every lower-token scan bail at its next column batch, while a strictly-newer
/// decode (even higher token) issued right after is never undercut.
#[tauri::command]
fn cancel_peaks(gen: State<'_, PeaksGen>, token: u64) {
    gen.0.fetch_max(token, std::sync::atomic::Ordering::Relaxed);
}

/// Peak overview for a fractional time window `[start_frac, end_frac]` (zoom detail).
#[tauri::command]
async fn session_peaks_range(
    gen: State<'_, PeaksGen>,
    token: u64,
    path: String,
    columns: usize,
    start_frac: f64,
    end_frac: f64,
    link_path: Option<String>,
) -> Result<PeaksDto, String> {
    // Share the active decode token (observe, don't raise it): a `cancel_peaks`
    // or a newer decode bumps the slot past `token`, so an in-flight refine
    // bails at its next batch instead of churning the card after we've moved on.
    let gen = gen.0.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<PeaksDto, String> {
        // Clone for the callback so `gen` itself stays usable for the final
        // cancelled check below.
        let gen_cb = gen.clone();
        let keep_going = move |_: usize, _: &[Vec<f32>], _: &[Vec<f32>]| {
            gen_cb.load(std::sync::atomic::Ordering::Relaxed) == token
        };
        let range = |p: &str| -> Result<xlive_core::Peaks, String> {
            let session = xlive_core::Session::open(p).map_err(|e| e.to_string())?;
            let total = session.selog.total_len_frames;
            let s = (start_frac.clamp(0.0, 1.0) * total as f64) as u64;
            let e = (end_frac.clamp(0.0, 1.0) * total as f64) as u64;
            // Zoom refine reads a small window, so it's always exact (sequential);
            // only the worker count varies by medium.
            xlive_core::compute_peaks_range_cb(
                &session,
                columns,
                s,
                e,
                scan_plan(p).0,
                xlive_core::ScanMode::Sequential,
                &keep_going,
            )
            .map_err(|err| err.to_string())
        };
        let mut pk = range(&path)?;
        if let Some(lp) = link_path {
            let pk2 = range(&lp)?;
            pk.min.extend(pk2.min);
            pk.max.extend(pk2.max);
            pk.channels += pk2.channels;
            pk.global_max = pk.global_max.max(pk2.global_max);
        }
        Ok(PeaksDto {
            channels: pk.channels,
            columns: pk.columns,
            global_max: pk.global_max,
            approximate: false, // refine is always an exact read of its window
            cancelled: gen.load(std::sync::atomic::Ordering::Relaxed) != token,
            min: pk.min,
            max: pk.max,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Transport / playback state reported to the UI.
#[derive(Serialize)]
struct AudioStateDto {
    /// Playhead position as a 0..1 fraction (from the audio clock).
    position: f64,
    playing: bool,
    /// Live per-channel input peak levels (0..1) + master L/R, for metering.
    levels: Vec<f32>,
    master_l: f32,
    master_r: f32,
}

/// Load (and start, paused) the playback engine for a session. Replacing the
/// previous engine drops it, which stops its audio and joins its threads.
#[tauri::command]
fn audio_load(
    path: String,
    link_path: Option<String>,
    state: State<'_, AudioStore>,
) -> Result<(), String> {
    let session = Session::open(&path).map_err(|e| e.to_string())?;
    let engine = match link_path {
        Some(lp) => {
            let b = Session::open(&lp).map_err(|e| e.to_string())?;
            AudioEngine::new_linked(&session, &b).map_err(|e| e.to_string())?
        }
        None => AudioEngine::new(&session).map_err(|e| e.to_string())?,
    };
    *state.0.lock().unwrap() = Some(engine);
    Ok(())
}

#[tauri::command]
fn audio_play(state: State<'_, AudioStore>) {
    if let Some(e) = state.0.lock().unwrap().as_ref() {
        e.play();
    }
}

#[tauri::command]
fn audio_pause(state: State<'_, AudioStore>) {
    if let Some(e) = state.0.lock().unwrap().as_ref() {
        e.pause();
    }
}

#[tauri::command]
fn audio_stop(state: State<'_, AudioStore>) {
    if let Some(e) = state.0.lock().unwrap().as_ref() {
        e.stop();
    }
}

#[tauri::command]
fn audio_seek(frac: f64, state: State<'_, AudioStore>) {
    if let Some(e) = state.0.lock().unwrap().as_ref() {
        e.seek_frac(frac);
    }
}

#[tauri::command]
fn audio_set_mute(ch: usize, value: bool, state: State<'_, AudioStore>) {
    if let Some(e) = state.0.lock().unwrap().as_ref() {
        e.set_mute(ch, value);
    }
}

#[tauri::command]
fn audio_set_solo(ch: usize, value: bool, state: State<'_, AudioStore>) {
    if let Some(e) = state.0.lock().unwrap().as_ref() {
        e.set_solo(ch, value);
    }
}

#[tauri::command]
fn audio_set_loop(enabled: bool, state: State<'_, AudioStore>) {
    if let Some(e) = state.0.lock().unwrap().as_ref() {
        e.set_loop(enabled);
    }
}

#[tauri::command]
fn audio_set_loop_region(start_frac: f64, end_frac: f64, state: State<'_, AudioStore>) {
    if let Some(e) = state.0.lock().unwrap().as_ref() {
        let total = e.total_frames();
        let s = (start_frac.clamp(0.0, 1.0) * total as f64) as u64;
        let f = (end_frac.clamp(0.0, 1.0) * total as f64) as u64;
        e.set_loop_region(s, f);
    }
}

#[tauri::command]
fn audio_set_gain(ch: usize, value: f64, state: State<'_, AudioStore>) {
    if let Some(e) = state.0.lock().unwrap().as_ref() {
        e.set_gain(ch, value as f32);
    }
}

#[tauri::command]
fn audio_set_pan(ch: usize, value: f64, state: State<'_, AudioStore>) {
    if let Some(e) = state.0.lock().unwrap().as_ref() {
        e.set_pan(ch, value as f32);
    }
}

#[tauri::command]
fn audio_set_master(value: f64, state: State<'_, AudioStore>) {
    if let Some(e) = state.0.lock().unwrap().as_ref() {
        e.set_master(value as f32);
    }
}

/// Export request from the frontend (fields are camelCase over the wire).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportRequest {
    path: String,
    dest: String,
    /// "mono" | "pairs" | "multi".
    layout: String,
    /// 16 | 24 | 32.
    bit: u16,
    start_frac: f64,
    end_frac: f64,
    /// Included channel indices (0-based), in output order.
    channels: Vec<usize>,
    /// Display name per included channel (parallel to `channels`).
    names: Vec<String>,
    /// Base name for the single multichannel file.
    multi_name: String,
    /// Marker fractions for an optional cue sheet (`None` = no cue sheet).
    cue: Option<Vec<f64>>,
    /// Linked partner session path (its channels follow the primary's).
    link_path: Option<String>,
}

#[derive(Serialize)]
struct ExportResult {
    files: Vec<String>,
    dest: String,
    count: usize,
}

/// Export the session to WAV(s). Runs on a blocking worker thread and emits
/// `export-progress` (whole-percent `i32`) as it writes; resolves with the
/// list of files written.
#[tauri::command]
async fn export_session(app: AppHandle, req: ExportRequest) -> Result<ExportResult, String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<ExportResult, String> {
        let session = Session::open(&req.path).map_err(|e| e.to_string())?;
        let link = match &req.link_path {
            Some(lp) => Some(Session::open(lp).map_err(|e| e.to_string())?),
            None => None,
        };
        let total = session.selog.total_len_frames;
        let start = (req.start_frac.clamp(0.0, 1.0) * total as f64) as u64;
        let end = (req.end_frac.clamp(0.0, 1.0) * total as f64) as u64;
        let layout = match req.layout.as_str() {
            "pairs" => xlive_core::Layout::Pairs,
            "multi" => xlive_core::Layout::Multi,
            _ => xlive_core::Layout::Mono,
        };
        let spec = xlive_core::ExportSpec {
            layout,
            bit_depth: req.bit,
            start_frame: start,
            end_frame: end,
            channels: req.channels,
            names: req.names,
            multi_name: req.multi_name,
            dest: std::path::PathBuf::from(&req.dest),
            cue_markers: req.cue,
        };
        let mut last = -1i32;
        let outcome = xlive_core::export(&session, link.as_ref(), &spec, |frac| {
            let pct = (frac * 100.0).round() as i32;
            if pct != last {
                last = pct;
                let _ = app.emit("export-progress", pct);
            }
        })
        .map_err(|e| e.to_string())?;
        Ok(ExportResult {
            files: outcome.files.iter().map(|p| p.display().to_string()).collect(),
            count: outcome.files.len(),
            dest: req.dest,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Request to synthesise a console-loadable test session (camelCase on the wire).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewSessionRequest {
    xlive_dir: String,
    channels: u32,
    sample_rate: u32,
    seconds: f64,
    /// Calendar time that becomes the folder name (FAT-packed).
    year: u16,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
    tone_hz: f64,
}

#[derive(Serialize)]
struct NewSessionResult {
    folder: String,
    folder_name: String,
}

/// Duplicate request: copy `src_path`'s session into a new timestamped folder.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DuplicateRequest {
    src_path: String,
    year: u16,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
}

/// Duplicate a session into a new timestamped folder beside it (copies the take
/// WAVs verbatim and writes a re-stamped SE_LOG so the folder name == new id).
/// Never overwrites. Copies the audio, so it can be large — runs off-thread.
#[tauri::command]
async fn duplicate_session(req: DuplicateRequest) -> Result<NewSessionResult, String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<NewSessionResult, String> {
        let src = std::path::PathBuf::from(&req.src_path);
        let session = Session::open(&src).map_err(|e| e.to_string())?;
        let parent = src
            .parent()
            .ok_or_else(|| "session has no parent folder".to_string())?;
        let raw = xlive_core::Timestamp {
            year: req.year,
            month: req.month,
            day: req.day,
            hour: req.hour,
            minute: req.minute,
            second: req.second,
        }
        .to_raw();
        let folder_name = format!("{raw:08X}");
        let dest = parent.join(&folder_name);
        if dest.exists() {
            return Err(format!("a session folder {folder_name} already exists"));
        }
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;

        // Copy each take WAV verbatim.
        for t in &session.takes {
            if let Some(name) = t.path.file_name() {
                std::fs::copy(&t.path, dest.join(name)).map_err(|e| e.to_string())?;
            }
        }
        // Re-stamp SE_LOG (offsets 0 + 12 = the new session id) and write it.
        let log_src = src.join("SE_LOG.BIN");
        let mut buf = std::fs::read(&log_src)
            .or_else(|_| std::fs::read(src.join("se_log.bin")))
            .map_err(|e| e.to_string())?;
        if buf.len() >= 16 {
            buf[0..4].copy_from_slice(&raw.to_le_bytes());
            buf[12..16].copy_from_slice(&raw.to_le_bytes());
        }
        std::fs::write(dest.join("SE_LOG.BIN"), &buf).map_err(|e| e.to_string())?;

        Ok(NewSessionResult {
            folder: dest.display().to_string(),
            folder_name,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Write a synthesised test session (folder + SE_LOG + one tone take) under an
/// X_LIVE directory. Never overwrites an existing folder. The on-card write
/// format is unvalidated against hardware — this is the physical test-run step.
#[tauri::command]
async fn create_session(app: AppHandle, req: NewSessionRequest) -> Result<NewSessionResult, String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<NewSessionResult, String> {
        let frames = (req.seconds * req.sample_rate as f64).max(1.0) as u64;
        let spec = xlive_core::NewSessionSpec {
            channels: req.channels,
            sample_rate: req.sample_rate,
            frames,
            timestamp: xlive_core::Timestamp {
                year: req.year,
                month: req.month,
                day: req.day,
                hour: req.hour,
                minute: req.minute,
                second: req.second,
            },
            xlive_dir: std::path::PathBuf::from(&req.xlive_dir),
            tone_hz: req.tone_hz,
        };
        let out = xlive_core::create_test_session(&spec, |frac| {
            let _ = app.emit("create-progress", (frac * 100.0).round() as i32);
        })
        .map_err(|e| e.to_string())?;
        Ok(NewSessionResult {
            folder: out.folder.display().to_string(),
            folder_name: out.folder_name,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn audio_state(state: State<'_, AudioStore>) -> AudioStateDto {
    match state.0.lock().unwrap().as_ref() {
        Some(e) => {
            let (master_l, master_r) = e.out_levels();
            AudioStateDto {
                position: e.position_frac(),
                playing: e.is_playing(),
                levels: e.levels(),
                master_l,
                master_r,
            }
        }
        None => AudioStateDto {
            position: 0.0,
            playing: false,
            levels: vec![],
            master_l: 0.0,
            master_r: 0.0,
        },
    }
}

/// Host OS string ("windows" | "macos" | "linux" | …) for per-platform UI.
#[tauri::command]
fn host_os() -> String {
    std::env::consts::OS.to_string()
}

/// One detected card: an `X_LIVE` folder found on a mounted volume.
#[derive(Serialize)]
struct CardDto {
    /// Absolute path to the `X_LIVE` folder.
    path: String,
    /// Mount point / drive root (e.g. "D:\\").
    drive: String,
    /// Friendly slot label ("SD-A", "SD-B", …).
    slot: String,
    label: String,
    sessions: u32,
    recorded: String,
    fmt: String,
    /// Storage kind: "Removable" (SD/USB) | "SSD" | "HDD" | "Disk".
    kind: String,
    used_pct: String,
    free: String,
}

fn human_bytes(b: u64) -> String {
    const GB: u64 = 1024 * 1024 * 1024;
    const MB: u64 = 1024 * 1024;
    if b >= GB {
        format!("{:.1} GB", b as f64 / GB as f64)
    } else if b >= MB {
        format!("{} MB", b / MB)
    } else {
        format!("{} KB", b / 1024)
    }
}

/// Scan mounted volumes for `X_LIVE` folders and summarise each as a card.
fn scan_cards() -> Vec<CardDto> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut out = Vec::new();
    for d in disks.list() {
        let xlive = d.mount_point().join("X_LIVE");
        if !xlive.is_dir() {
            continue;
        }
        let sessions = xlive_core::list_sessions(&xlive).unwrap_or_default();
        let recorded: u64 = sessions
            .iter()
            .flat_map(|s| s.takes.iter())
            .map(|t| t.file_size)
            .sum();
        let total = d.total_space();
        let avail = d.available_space();
        let used = total.saturating_sub(avail);
        let used_pct = format!("{}%", (used * 100).checked_div(total).unwrap_or(0));
        let fmt = sessions
            .first()
            .map(|s| format!("{} ch · {} kHz", s.channels(), s.sample_rate() / 1000))
            .unwrap_or_else(|| "Wing / X32".to_string());
        // Real identifiers: the volume label (card name) + drive letter.
        let name = d.name().to_string_lossy().trim().to_string();
        let drive_letter = d
            .mount_point()
            .display()
            .to_string()
            .trim_end_matches(['\\', '/'])
            .to_string();
        // slot = volume name (falls back to the drive letter); label = the mount
        // location, always the drive letter (the UI hides it when it equals slot).
        let slot = if name.is_empty() { drive_letter.clone() } else { name };
        let label = drive_letter.clone();
        let kind = if d.is_removable() {
            "Removable".to_string()
        } else {
            match d.kind() {
                sysinfo::DiskKind::SSD => "SSD".to_string(),
                sysinfo::DiskKind::HDD => "HDD".to_string(),
                _ => "Disk".to_string(),
            }
        };
        out.push(CardDto {
            path: xlive.display().to_string(),
            drive: d.mount_point().display().to_string(),
            slot,
            label,
            sessions: sessions.len() as u32,
            recorded: human_bytes(recorded),
            fmt,
            kind,
            used_pct,
            free: human_bytes(avail),
        });
    }
    out
}

/// One-shot card list for the initial Launcher load. Live updates arrive via
/// the `cards-changed` event emitted by the watcher started in `run`.
#[tauri::command]
async fn detect_cards() -> Vec<CardDto> {
    tauri::async_runtime::spawn_blocking(scan_cards)
        .await
        .unwrap_or_default()
}

/// A volume that could be linked as the partner half (the Link modal list).
#[derive(Serialize)]
struct LinkCandidateDto {
    /// X_LIVE folder path on the candidate volume.
    path: String,
    drive: String,
    slot: String,
    label: String,
    kind: String,
    /// True when this volume holds a matching session (same folder + sample rate).
    has_match: bool,
    /// The matching session's channel count (0 when no match) — the partner half size.
    channels: u32,
}

/// Scan other mounted volumes for X_LIVE folders, flagging the one that holds a
/// session named `folder` AT THE SAME SAMPLE RATE (the matching half — the rate
/// check guards against pairing two unrelated sessions). Excludes the open card.
#[tauri::command]
async fn link_candidates(folder: String, exclude_path: String, rate: u32) -> Vec<LinkCandidateDto> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::new();
        for d in sysinfo::Disks::new_with_refreshed_list().list() {
            let xlive = d.mount_point().join("X_LIVE");
            if !xlive.is_dir() {
                continue;
            }
            let path = xlive.display().to_string();
            if path == exclude_path {
                continue; // skip the currently-open card
            }
            // A real pair shares the start folder name AND sample rate; report
            // the partner's own channel count (8/16/32 — never assume 32).
            let (has_match, channels) = match Session::open(xlive.join(&folder)) {
                Ok(s) => (s.sample_rate() == rate, s.channels()),
                Err(_) => (false, 0),
            };
            let name = d.name().to_string_lossy().trim().to_string();
            let drive_letter = d
                .mount_point()
                .display()
                .to_string()
                .trim_end_matches(['\\', '/'])
                .to_string();
            let slot = if name.is_empty() { drive_letter.clone() } else { name };
            let kind = if d.is_removable() {
                "Removable".to_string()
            } else {
                match d.kind() {
                    sysinfo::DiskKind::SSD => "SSD".to_string(),
                    sysinfo::DiskKind::HDD => "HDD".to_string(),
                    _ => "Disk".to_string(),
                }
            };
            out.push(LinkCandidateDto {
                path,
                drive: d.mount_point().display().to_string(),
                slot,
                label: drive_letter,
                kind,
                has_match,
                channels,
            });
        }
        out
    })
    .await
    .unwrap_or_default()
}

/// Watch the open X_LIVE folder and emit `sessions-changed` when session
/// folders are added/removed on disk (debounced). An empty path clears it.
#[tauri::command]
fn set_session_watch(path: String, app: AppHandle, store: State<'_, WatchStore>) -> Result<(), String> {
    use std::sync::mpsc;
    // Dropping the previous watcher stops the old watch (and ends its thread).
    *store.0.lock().unwrap() = None;
    if path.is_empty() {
        return Ok(());
    }
    // Watch the resolved X_LIVE folder (non-recursive) for session add/remove.
    let mut watch_path = std::path::PathBuf::from(&path);
    let child = watch_path.join("X_LIVE");
    if child.is_dir() {
        watch_path = child;
    }
    if !watch_path.is_dir() {
        return Ok(());
    }

    let (tx, rx) = mpsc::channel::<()>();
    let mut watcher: RecommendedWatcher =
        notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if res.is_ok() {
                let _ = tx.send(());
            }
        })
        .map_err(|e| e.to_string())?;
    watcher
        .watch(&watch_path, RecursiveMode::NonRecursive)
        .map_err(|e| e.to_string())?;

    // Coalesce a burst of events, then re-scan + emit once.
    let emit_path = path.clone();
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            while rx.recv_timeout(std::time::Duration::from_millis(300)).is_ok() {}
            let summaries = list_summaries(&emit_path).unwrap_or_default();
            let _ = app.emit("sessions-changed", &summaries);
        }
    });

    *store.0.lock().unwrap() = Some(watcher);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AudioStore(Mutex::new(None)))
        .manage(WatchStore(Mutex::new(None)))
        .manage(PeaksGen(std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0))))
        .setup(|app| {
            // Watch for card insert/remove and push updates to the UI via the
            // `cards-changed` event — no front-end polling loop needed. A single
            // backend thread enumerates disks and emits only when the set changes.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let mut last = String::new();
                loop {
                    let cards = scan_cards();
                    let sig: String = cards
                        .iter()
                        .map(|c| format!("{}|{}|{}", c.drive, c.sessions, c.free))
                        .collect::<Vec<_>>()
                        .join(";");
                    if sig != last {
                        last = sig;
                        let _ = handle.emit("cards-changed", &cards);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_sessions,
            session_peaks,
            cancel_peaks,
            session_peaks_range,
            audio_load,
            audio_play,
            audio_pause,
            audio_stop,
            audio_seek,
            audio_set_mute,
            audio_set_solo,
            audio_set_loop,
            audio_set_loop_region,
            audio_set_gain,
            audio_set_pan,
            audio_set_master,
            export_session,
            create_session,
            duplicate_session,
            audio_state,
            host_os,
            detect_cards,
            link_candidates,
            set_session_watch
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

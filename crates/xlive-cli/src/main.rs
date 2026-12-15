//! `xlive` — headless CLI over `xlive-core` for inspecting X-Live / W-Live
//! cards. Fast validation and (later) batch export/import.

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use xlive_core::{list_sessions, Session};

#[derive(Parser)]
#[command(name = "xlive", version, about = "Inspect Behringer X-Live / W-Live SD recordings")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List every session on a card or X_LIVE folder.
    List {
        /// Path to the card root or the X_LIVE folder (e.g. D:\ or D:\X_LIVE).
        path: PathBuf,
    },
    /// Show detailed info for one session folder.
    Info {
        /// Path to a single session folder (e.g. D:\X_LIVE\5C7D4906).
        path: PathBuf,
        /// Also read and print each take's WAV header.
        #[arg(long)]
        headers: bool,
    },
    /// Print a per-channel peak overview for one session (verification).
    Peaks {
        /// Path to a single session folder.
        path: PathBuf,
        /// Number of overview columns to compute.
        #[arg(long, default_value_t = 80)]
        columns: usize,
    },
    /// Play a session to the default audio output (stereo downmix; verification).
    Play {
        /// Path to a single session folder.
        path: PathBuf,
        /// Seconds to play before stopping.
        #[arg(long, default_value_t = 15.0)]
        seconds: f64,
        /// Start position as a 0..1 fraction.
        #[arg(long, default_value_t = 0.0)]
        from: f64,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::List { path } => cmd_list(&path),
        Command::Info { path, headers } => cmd_info(&path, headers),
        Command::Peaks { path, columns } => cmd_peaks(&path, columns),
        Command::Play { path, seconds, from } => cmd_play(&path, seconds, from),
    }
}

fn cmd_list(path: &std::path::Path) -> Result<()> {
    let sessions = list_sessions(path)
        .with_context(|| format!("listing sessions under {}", path.display()))?;
    if sessions.is_empty() {
        println!("No sessions found under {}", path.display());
        return Ok(());
    }
    println!("{} session(s):\n", sessions.len());
    println!(
        "{:<10}  {:<19}  {:>3}  {:>5}  {:>5}  {:>10}",
        "FOLDER", "STARTED", "CH", "RATE", "TAKES", "DURATION"
    );
    for s in &sessions {
        println!(
            "{:<10}  {:<19}  {:>3}  {:>5}  {:>5}  {:>10}",
            s.folder_name,
            s.timestamp.to_string(),
            s.channels(),
            s.sample_rate(),
            s.selog.take_count,
            fmt_duration(s.duration_secs()),
        );
    }
    Ok(())
}

fn cmd_info(path: &std::path::Path, headers: bool) -> Result<()> {
    let s = Session::open(path)
        .with_context(|| format!("opening session at {}", path.display()))?;

    println!("Session     {}", s.folder_name);
    println!("Started     {}", s.timestamp);
    println!("Variant     {}", s.variant);
    println!("Channels    {}", s.channels());
    println!("Sample rate {} Hz", s.sample_rate());
    println!(
        "Duration    {}  ({} frames)",
        fmt_duration(s.duration_secs()),
        s.selog.total_len_frames
    );
    println!(
        "Session id  0x{:08X} (dup 0x{:08X})",
        s.selog.session_id, s.selog.session_id_dup
    );
    println!("Markers     {}", s.selog.marker_count);
    for m in &s.selog.markers {
        let t = m.position_samples as f64 / s.sample_rate() as f64;
        println!("  - {} @ {}", fmt_duration(t), m.name);
    }

    println!("\nTakes ({}):", s.takes.len());
    for t in &s.takes {
        print!(
            "  [{:>3}] {:<14} {:>14} bytes  declared {:>12} smp",
            t.index,
            t.path.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
            t.file_size,
            t.declared_samples,
        );
        if headers {
            match s.take_header(t) {
                Ok(h) => print!(
                    "  | fmt {} ch {} Hz {}-bit, data@{} len {}",
                    h.channels, h.sample_rate, h.bits_per_sample, h.data_offset, h.data_len
                ),
                Err(e) => print!("  | header error: {e}"),
            }
        }
        println!();
    }
    Ok(())
}

fn cmd_peaks(path: &std::path::Path, columns: usize) -> Result<()> {
    let s = Session::open(path)
        .with_context(|| format!("opening session at {}", path.display()))?;
    let pk = xlive_core::compute_peaks(&s, columns, 4)
        .with_context(|| "computing peaks")?;

    println!("Session    {}", s.folder_name);
    println!("Channels   {}", pk.channels);
    println!("Columns    {}", pk.columns);
    println!("Global max {:.4}  (≈1.0 means full-scale; verifies 32-bit justification)", pk.global_max);
    println!();

    // ASCII amplitude ramp, scaled to absolute 0..1 so silent channels read blank.
    let ramp: Vec<char> = " .:-=+*#%@".chars().collect();
    for ch in 0..pk.channels {
        // Absolute level per column = max(|min|, |max|).
        let level: Vec<f32> = pk.max[ch]
            .iter()
            .zip(&pk.min[ch])
            .map(|(&hi, &lo)| hi.abs().max(lo.abs()))
            .collect();
        let chmax = level.iter().copied().fold(0f32, f32::max);
        let spark: String = level
            .iter()
            .map(|&v| ramp[((v.clamp(0.0, 1.0)) * (ramp.len() - 1) as f32).round() as usize])
            .collect();
        println!("{:>3}  max {:5.3}  |{}|", ch + 1, chmax, spark);
    }
    Ok(())
}

fn cmd_play(path: &std::path::Path, seconds: f64, from: f64) -> Result<()> {
    use std::io::Write;
    let s = Session::open(path).with_context(|| format!("opening session at {}", path.display()))?;
    let engine = xlive_core::audio::AudioEngine::new(&s).context("starting audio engine")?;
    println!(
        "Playing {} — {} ch @ {} Hz, {:.1}s total. Stereo monitor downmix to default output.",
        s.folder_name,
        s.channels(),
        engine.sample_rate(),
        engine.total_frames() as f64 / engine.sample_rate() as f64
    );
    engine.seek_frac(from);
    engine.play();
    let start = std::time::Instant::now();
    while start.elapsed().as_secs_f64() < seconds && engine.is_playing() {
        std::thread::sleep(std::time::Duration::from_millis(250));
        print!(
            "\r  position {:>5.1}%   ",
            engine.position_frac() * 100.0
        );
        std::io::stdout().flush().ok();
    }
    engine.stop();
    println!("\nstopped.");
    Ok(())
}

fn fmt_duration(secs: f64) -> String {
    let total = secs.round() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

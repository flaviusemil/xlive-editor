/** One session row, mirroring the `SessionSummary` DTO from the Rust backend. */
export interface SessionSummary {
  /** 8-hex-char folder name (FAT-packed start time; immutable). */
  folder_name: string;
  /** Decoded start time, "YYYY-MM-DD HH:MM:SS". */
  started: string;
  channels: number;
  sample_rate: number;
  take_count: number;
  marker_count: number;
  /** Per-channel frame count. */
  total_frames: number;
  duration_secs: number;
  /** Total size on disk of all take files, in bytes. */
  total_bytes: number;
  /** Storage label (e.g. "D:" on Windows). */
  card: string;
  /** Absolute path to the session folder. */
  path: string;
}

/** A detected card (X_LIVE folder on a mounted volume), from `detect_cards`. */
export interface CardInfo {
  path: string;
  drive: string;
  slot: string;
  label: string;
  sessions: number;
  recorded: string;
  fmt: string;
  /** "Removable" (SD/USB) | "SSD" | "HDD" | "Disk". */
  kind: string;
  used_pct: string;
  free: string;
}

/** A recently-opened card/folder (persisted locally). */
export interface RecentEntry {
  path: string;
  name: string;
  sub: string;
  when: number;
}

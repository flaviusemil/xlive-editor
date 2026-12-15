/**
 * Central application state (Svelte 5 runes).
 *
 * A single `app` instance is imported by every component. Mutating its
 * `$state` fields drives reactivity. Transport controls the Rust audio engine
 * (via Tauri commands); the playhead `frac` is polled from the real audio
 * clock while playing.
 */
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import type { CardInfo, RecentEntry, SessionSummary } from './types';

/**
 * Columns decoded once for the full-session base envelope (cached). High enough
 * that slicing it stays visually sharp across normal zoom, so the waveform
 * quality is uniform while scrolling (no low→high "regenerate" pop). Decoded
 * once per session, off-thread + parallel, so the cost is paid only on select.
 */
const BASE_COLUMNS = 3000;
/** Columns rendered for the timeline view (slice of the base, or a refine). */
const DISPLAY_COLUMNS = 900;
/**
 * Only refine (re-decode the exact window at full detail) once the base
 * envelope is being upscaled past this many source columns in view — i.e. at
 * deep zoom where a brief sharpen is expected. Below this, the base slice is
 * already crisp, so we never swap and the quality looks uniform.
 */
const REFINE_MIN_BASE_COLS = 400;

/** Reply shape from the `session_peaks` / `session_peaks_range` commands. */
type PeaksReply = {
  channels: number;
  columns: number;
  global_max: number;
  /** True when a representative subsample was used (UI upgrades to exact in bg). */
  approximate: boolean;
  /** True when the scan was superseded/incomplete — do NOT apply or cache it. */
  cancelled: boolean;
  min: number[][];
  max: number[][];
};

/** Working options for the export dialog. */
type ExportOpts = {
  layout: 'mono' | 'pairs' | 'multi';
  bit: '16' | '24' | '32';
  range: 'whole' | 'sel' | 'markers';
  /** For `range: 'markers'`: start/end indices into the sorted marker list. */
  mFrom: number;
  mTo: number;
  /** Channels toggled OFF (excluded), by index. */
  chOff: Record<number, boolean>;
  unmutedOnly: boolean;
  useNames: boolean;
  cue: boolean;
  dest: string;
  /** 0..100 while/after exporting; null when idle. */
  progress: number | null;
  done: boolean;
};

/** Working options for the new-session dialog. */
type NewSessionOpts = { name: string; slot: 'SD-A' | 'SD-B'; rate: '48 kHz' | '44.1 kHz' };

/** A volume that could be linked as the partner half (Link modal row). */
type LinkCandidate = {
  path: string;
  drive: string;
  slot: string;
  label: string;
  kind: string;
  has_match: boolean;
  channels: number;
};

class AppState {
  /** Sessions as returned by the backend (unsorted). */
  sessions = $state<SessionSummary[]>([]);
  /** folder_name of the selected session. */
  selId = $state<string | null>(null);
  playing = $state(false);
  /** Playhead position as a 0–1 fraction of session length. */
  frac = $state(0);
  /** Live per-channel input meter levels (0..1) while playing; empty when not. */
  levels = $state<number[]>([]);
  /** Live master L/R output meter levels (0..1) while playing. */
  masterLevel = $state<{ l: number; r: number }>({ l: 0, r: 0 });
  /** Per-track mute / solo, keyed by channel index. */
  muted = $state<Record<number, boolean>>({});
  soloed = $state<Record<number, boolean>>({});
  /** User-given names overriding the embedded/decoded title, by folder_name. */
  names = $state<Record<string, string>>({});
  /** Markers (fractional 0–1, kept sorted) per session folder_name. */
  markersBySession = $state<Record<string, number[]>>({});

  cardPath = $state('D:\\X_LIVE');
  loading = $state(false);
  error = $state('');
  loaded = $state(false);
  /** Host OS for the per-platform title bar ('windows' | 'macos' | 'linux' | ''). */
  os = $state('');

  /** Top-level view. */
  view = $state<'launcher' | 'editor'>('launcher');
  /** Detected cards shown in the Launcher. */
  cards = $state<CardInfo[]>([]);
  /** Recently-opened cards/folders (persisted in localStorage). */
  recents = $state<RecentEntry[]>([]);
  /** Slot label of the currently-open card (e.g. the volume name). */
  cardLabel = $state('SD-A');
  /** Storage info for the open card (rail footer), when known. */
  openCardInfo = $state<CardInfo | null>(null);
  /** Session rail expanded vs collapsed. */
  railOpen = $state(true);
  /** Transport loop toggle (wraps playback at end of the session). */
  loop = $state(false);
  /** Markers panel expanded vs collapsed. */
  markersOpen = $state(true);
  /** Mixer drawer expanded vs collapsed, and its height in px (resizable). */
  mixerOpen = $state(false);
  drawerH = $state(380);
  /** Track selected by clicking its row — green accent + mixer scroll-to. */
  selTrack = $state<number | null>(null);

  /** Export dialog open + its working options. */
  showExport = $state(false);
  exp = $state<ExportOpts>({
    layout: 'mono',
    bit: '24',
    range: 'whole',
    mFrom: 0,
    mTo: 0,
    chOff: {},
    unmutedOnly: false,
    useNames: true,
    cue: false,
    dest: '',
    progress: null,
    done: false,
  });
  exportError = $state('');
  /** Export progress timing for the live ETA (epoch ms; estimate in ms). */
  expStartedAt = 0;
  expTotalEst = 0;
  /** Estimated seconds remaining for the running export (null = unknown/idle). */
  etaSecs = $state<number | null>(null);
  #etaTimer: ReturnType<typeof setInterval> | null = null;

  /** New-session dialog open + its working options. */
  showNew = $state(false);
  nw = $state<NewSessionOpts>({ name: '', slot: 'SD-A', rate: '48 kHz' });
  creating = $state(false);
  newError = $state('');

  /** Link-another-card (64-ch) dialog + the linked partner volume (or null). */
  showLink = $state(false);
  linkCandidates = $state<LinkCandidate[]>([]);
  linkB = $state<{ path: string; label: string; channels: number } | null>(null);
  /**
   * Per-channel linear gain (0..1, default 1 = unity) and pan (-1..1, default
   * 0 = centre), plus the master gain. Absent keys read as the default. These
   * drive the live monitor downmix only — the decoded data is never altered.
   */
  gains = $state<Record<number, number>>({});
  pans = $state<Record<number, number>>({});
  /** Master fader THROW (0..1); unity = 0.75. */
  masterGain = $state(0.75);

  /** Zoom window over the session: [viewStart, viewStart+viewSpan] in 0..1. */
  viewStart = $state(0);
  viewSpan = $state(1);
  /** Selection / loop region (0..1) — also the export "Selection" range. */
  selStart = $state(0);
  selEnd = $state(1);
  selDragging = $state(false);
  /** Waveform (re)compute shimmer. */
  computing = $state(false);
  /** Determinate decode progress (0..1) for the slow first-overview scan. */
  peaksProgress = $state(0);
  /** Per-channel custom track names + inline-edit state. */
  trackNames = $state<Record<number, string>>({});
  editingTrack = $state<number | null>(null);
  trackNameVal = $state('');
  /** App-local hidden ("deleted") sessions, by folder_name. */
  deleted = $state<Record<string, boolean>>({});
  /** Rename-dialog target session (folder_name) + working value. */
  renameTarget = $state<string | null>(null);
  renameVal = $state('');
  /** Open session context menu (or null). */
  ctx = $state<{ folder: string; x: number; y: number } | null>(null);

  /**
   * Per-channel signed min/max envelope for the CURRENT VIEW (−1..1) — either
   * sliced from the cached base (instant, on zoom) or a refined high-detail
   * recompute. The timeline fills between min and max; meters read the level as
   * `max(|min|, |max|)`.
   */
  peakMin = $state<number[][]>([]);
  peakMax = $state<number[][]>([]);
  /** folder_name the current view peaks belong to (avoids redundant fetches). */
  peaksFor = $state<string | null>(null);
  /**
   * Full-session min/max envelope, decoded ONCE per session. Zoom/pan slices
   * this in memory (no disk re-read, no shimmer); only deep zoom triggers a
   * silent background refine for extra detail. PLAIN (non-reactive) fields:
   * read only imperatively by `#sliceView`, and filled column-by-column during
   * the progressive decode — proxying every cell would be needless overhead.
   */
  baseMin: number[][] = [];
  baseMax: number[][] = [];
  baseFor: string | null = null;
  /**
   * Monotonic decode id; echoed by `peaks-chunk` events so a session switch
   * discards stale chunks, and matched against the backend's `PeaksGen` slot to
   * cancel superseded scans. SEEDED FROM `Date.now()` (not 0) so it stays ahead
   * of the backend's persistent `gen` across a webview reload — otherwise, on a
   * dev hot-reload (Rust process survives, so `gen` stays high) a fresh token
   * would be BELOW `gen`, the backend would bail every scan as "superseded",
   * and the near-empty result would pass the frontend token guard and get
   * cached → the first sessions render blank permanently. See [[xlive-peaks-perf]].
   */
  #peaksToken = Date.now();
  /** rAF handle coalescing progressive-chunk re-slices into one redraw per frame. */
  #chunkRaf: ReturnType<typeof requestAnimationFrame> | null = null;
  /**
   * folder_name whose base envelope is loaded — a PLAIN (non-reactive) field so
   * `loadPeaks` can dedupe without the session-load effect taking a dependency
   * on peak/view state (which would make zooming re-trigger a view reset).
   */
  #baseLoadedFor: string | null = null;
  /**
   * In-memory LRU cache of decoded base envelopes by folder_name, so switching
   * back to a session is instant instead of re-decoding off the (slow) card.
   * Invalidated by a content signature (frames + bytes); capped to a few entries.
   */
  #baseCache = new Map<string, { min: number[][]; max: number[][]; sig: string; exact: boolean }>();
  /**
   * A pending/active "upgrade the representative scan to exact" job for the
   * current session (seek-bound media only), and whether one is running now.
   * Runs in the background ONLY while idle, so it never competes with playback
   * for the card; cancelled on play, re-armed on pause/stop.
   */
  #exact: { path: string; target: string; loadKey: string; sig: string; linkPath: string | null } | null = null;
  #exactRunning = false;
  /** Monotonic id so a superseded background refine can't clobber a newer view. */
  #refineSeq = 0;
  /** Auto-clear timer for the clicked-track accent. */
  #selTrackTimer: ReturnType<typeof setTimeout> | null = null;
  /**
   * Waveform display scaling — a VIEW option only; never alters the decoded
   * data. `false` = true levels (each peak drawn at its real 0 dBFS-relative
   * amplitude); `true` = fit each channel to its own peak so quiet channels
   * are still readable.
   */
  waveFit = $state(false);
  /**
   * Amplitude scale (orthogonal to FIT): `false` = linear, `true` = dB/log so
   * quiet channels lift off the midline. Under FIT it reads dB-below-channel-peak.
   */
  waveDb = $state(false);

  /** folder_name whose audio engine is currently loaded in the backend. */
  #audioFor: string | null = null;
  /** Monotonic load id so a superseded loadAudio() can't clobber a newer one. */
  #audioLoadSeq = 0;
  /** Last audio engine error (e.g. no output device), surfaced to the UI. */
  audioError = $state('');
  /** Interval that polls the audio clock for the playhead while playing. */
  #poll: ReturnType<typeof setInterval> | null = null;
  /** Debounce for re-fetching peaks after a zoom/pan change. */
  #viewTimer: ReturnType<typeof setTimeout> | null = null;

  // ---- derived views ---------------------------------------------------

  /** Sessions newest-first (the Wing list order). */
  get sorted(): SessionSummary[] {
    return this.sessions
      .filter((s) => !this.deleted[s.folder_name])
      .sort((a, b) => b.started.localeCompare(a.started));
  }

  /** Effective channel count: the session's, doubled when a card is linked. */
  get channelCount(): number {
    const base = this.sel?.channels ?? 0;
    return this.linkB ? base + this.linkB.channels : base;
  }
  /** Partner session path for the current selection (same folder on the linked card). */
  get linkSessionPath(): string | null {
    if (!this.linkB || !this.sel) return null;
    const sep = this.linkB.path.includes('\\') ? '\\' : '/';
    return this.linkB.path + sep + this.sel.folder_name;
  }
  /** Channel range the partner half contributes, e.g. "ch 33–64". */
  get linkRangeLabel(): string {
    const n = this.sel?.channels ?? 32;
    return `ch ${n + 1}–${n + 32}`;
  }

  /**
   * The loaded volume for the rail header/footer: `WING_REC_01 (E:)` on
   * Windows (volume name + drive), just the volume name on macOS/Linux.
   */
  get currentProject(): string {
    const info = this.openCardInfo;
    const name = info?.slot ?? this.cardLabel;
    if (this.os === 'windows' && info?.label && info.label !== name) {
      return `${name} (${info.label})`;
    }
    return name;
  }

  /** Whether the selection/loop region is "active" (sub-range / loop / dragging). */
  get selActive(): boolean {
    return this.selDragging || this.loop || this.selStart > 0.001 || this.selEnd < 0.999;
  }

  /** Zoom readout, e.g. "×3.2" / "×40". */
  get zoomLabel(): string {
    const z = 1 / this.viewSpan;
    return '×' + (z < 9.95 ? z.toFixed(1) : String(Math.round(z)));
  }

  get sel(): SessionSummary | undefined {
    return this.sessions.find((s) => s.folder_name === this.selId) ?? this.sorted[0];
  }

  get duration(): number {
    return this.sel?.duration_secs ?? 0;
  }

  /** Seed for the placeholder waveform (stable per session). */
  get waveSeed(): number {
    const id = this.sel?.folder_name;
    if (!id) return 1;
    return this.sorted.findIndex((s) => s.folder_name === id) + 1;
  }

  get anySolo(): boolean {
    return Object.values(this.soloed).some(Boolean);
  }

  /** Sorted marker fractions for the selected session. */
  get markers(): number[] {
    const id = this.sel?.folder_name;
    return id ? (this.markersBySession[id] ?? []) : [];
  }

  get nextMarkerLabel(): string {
    return 'M' + (this.markers.length + 1);
  }

  /**
   * Per-channel fader THROW (0..1 screen position) with default = unity (0.75).
   * The audio gain is the throw mapped through the dB taper, not the throw.
   */
  gainThrow(i: number): number {
    return this.gains[i] ?? 0.75;
  }
  panOf(i: number): number {
    return this.pans[i] ?? 0;
  }

  /**
   * Console fader law: map a 0..1 throw to dB via a logarithmic audio taper
   * (unity 0 dB at ~75% throw, +10 dB at the top, −∞ at the bottom). Returns
   * `null` for −∞ (silence). Breakpoints match the design prototype.
   */
  faderDb(p: number): number | null {
    if (p <= 0.02) return null;
    const pts: [number, number][] = [
      [0.02, -90], [0.15, -60], [0.3, -40], [0.5, -20], [0.75, 0], [1, 10],
    ];
    for (let i = 1; i < pts.length; i++) {
      if (p <= pts[i][0]) {
        const a = pts[i - 1];
        const b = pts[i];
        return a[1] + ((b[1] - a[1]) * (p - a[0])) / (b[0] - a[0]);
      }
    }
    return 10;
  }
  /** Throw → linear amplitude for the engine (0 at −∞, 1 at unity, ~3.16 at +10 dB). */
  throwToLinear(p: number): number {
    const db = this.faderDb(p);
    return db == null ? 0 : Math.pow(10, db / 20);
  }
  /** dB readout string for a throw ("−∞", "0.0", "+3.2", "−12.4"). */
  dbLabel(p: number): string {
    const db = this.faderDb(p);
    if (db == null) return '−∞';
    return (db > 0 ? '+' : db < 0 ? '−' : '') + Math.abs(db).toFixed(1);
  }

  /** Title = user name if set, else the decoded start datetime. */
  titleOf(s: SessionSummary): string {
    const n = this.names[s.folder_name];
    return n != null && n !== '' ? n : s.started;
  }

  hasName(s: SessionSummary): boolean {
    const n = this.names[s.folder_name];
    return n != null && n !== '';
  }

  // ---- actions ---------------------------------------------------------

  async load(path?: string): Promise<void> {
    if (path != null) this.cardPath = path;
    this.loading = true;
    this.error = '';
    try {
      this.sessions = await invoke<SessionSummary[]>('list_sessions', { path: this.cardPath });
      this.loaded = true;
      if (this.sessions.length && (this.selId == null || !this.sessions.some((s) => s.folder_name === this.selId))) {
        this.selId = this.sorted[0].folder_name;
        this.frac = 0;
      }
    } catch (e) {
      this.error = String(e);
      this.sessions = [];
    } finally {
      this.loading = false;
    }
  }

  /** Detect the host OS once, for the per-platform title bar. */
  async detectOs(): Promise<void> {
    try {
      this.os = await invoke<string>('host_os');
    } catch {
      this.os = '';
    }
  }

  /** Scan for mounted cards (for the Launcher) and load the recent list. */
  async detectCards(): Promise<void> {
    try {
      this.cards = await invoke<CardInfo[]>('detect_cards');
    } catch (e) {
      console.error('detect_cards failed', e);
      this.cards = [];
    }
    this.#loadRecents();
    this.#loadNames();
  }

  #loadRecents(): void {
    try {
      this.recents = JSON.parse(localStorage.getItem('xlive.recents') ?? '[]');
    } catch {
      this.recents = [];
    }
  }

  #pushRecent(path: string, name: string, sub: string): void {
    const entry: RecentEntry = { path, name, sub, when: Date.now() };
    this.recents = [entry, ...this.recents.filter((r) => r.path !== path)].slice(0, 8);
    try {
      localStorage.setItem('xlive.recents', JSON.stringify(this.recents));
    } catch {
      /* ignore */
    }
  }

  /** Open a card/folder and switch to the editor. */
  async openCard(path: string, label?: string, info?: CardInfo): Promise<void> {
    this.cardPath = path;
    if (label) this.cardLabel = label;
    this.openCardInfo = info ?? null;
    await this.load(path);
    const name = label ?? this.cardLabel;
    this.#pushRecent(path, name, this.currentProject);
    this.view = 'editor';
    try {
      await invoke('set_session_watch', { path: this.cardPath });
    } catch (e) {
      console.error('set_session_watch failed', e);
    }
  }

  /** Browse for an X_LIVE folder via the native dialog. */
  async browse(): Promise<void> {
    try {
      const dir = await openDialog({ directory: true, title: 'Select an X_LIVE folder (or its parent)' });
      if (typeof dir === 'string') await this.openCard(dir, 'Folder');
    } catch (e) {
      console.error('browse failed', e);
    }
  }

  /** Return to the Launcher (stops playback + any decode, re-scans cards). */
  backToLauncher(): void {
    this.#cancelPeaks(); // drop pending upgrade + stop any scan BEFORE stop() re-arms
    void this.stop();
    this.view = 'launcher';
    void invoke('set_session_watch', { path: '' });
    this.detectCards();
  }

  /** Subscribe to backend events: card hotswap + session-folder changes. */
  async listenEvents(): Promise<void> {
    try {
      await listen<CardInfo[]>('cards-changed', (e) => {
        this.cards = e.payload;
      });
      await listen<SessionSummary[]>('sessions-changed', (e) => {
        this.#onSessionsChanged(e.payload);
      });
      await listen<number>('export-progress', (e) => {
        if (!this.exp.done && this.exp.progress != null) {
          this.exp = { ...this.exp, progress: e.payload };
          this.#updateEta(e.payload); // refresh the total-time estimate
        }
      });
      // Determinate progress for the (slow, off-card) first peak decode. Tagged
      // with the decode token so a superseded scan's late ticks are ignored.
      await listen<{ token: number; frac: number }>('peaks-progress', (e) => {
        if (this.computing && e.payload.token === this.#peaksToken) {
          this.peaksProgress = e.payload.frac;
        }
      });
      // Streamed columns: paint the waveform in left-to-right as it decodes.
      await listen<{ token: number; ch_from: number; from: number; min: number[][]; max: number[][] }>(
        'peaks-chunk',
        (e) => this.#onPeaksChunk(e.payload),
      );
    } catch (e) {
      console.error('event listen failed', e);
    }
  }

  /** A session folder was added/removed on disk while the card is open. */
  #onSessionsChanged(list: SessionSummary[]): void {
    this.sessions = list;
    if (this.selId && !list.some((s) => s.folder_name === this.selId)) {
      void this.stop();
      this.selId = this.sorted[0]?.folder_name ?? null;
    }
  }

  // ---- session rail / rename / context menu ----------------------------

  toggleRail(): void {
    this.railOpen = !this.railOpen;
  }

  toggleMarkers(): void {
    this.markersOpen = !this.markersOpen;
  }

  async toggleLoop(): Promise<void> {
    this.loop = !this.loop;
    try {
      await invoke('audio_set_loop_region', { startFrac: this.selStart, endFrac: this.selEnd });
      await invoke('audio_set_loop', { enabled: this.loop });
    } catch (e) {
      console.error(e);
    }
  }
  /** Push the current selection to the engine as the loop region (when looping). */
  #syncLoopRegion(): void {
    if (!this.loop) return;
    invoke('audio_set_loop_region', { startFrac: this.selStart, endFrac: this.selEnd }).catch(
      () => {},
    );
  }

  // ---- mixer -----------------------------------------------------------

  toggleMixer(): void {
    this.mixerOpen = !this.mixerOpen;
  }
  setDrawerH(h: number): void {
    this.drawerH = Math.min(560, Math.max(320, Math.round(h)));
  }
  /** `v` is the fader THROW (0..1); the engine gets the tapered linear gain. */
  async setGain(i: number, v: number): Promise<void> {
    const c = Math.min(1, Math.max(0, v));
    this.gains = { ...this.gains, [i]: c };
    try {
      await invoke('audio_set_gain', { ch: i, value: this.throwToLinear(c) });
    } catch (e) {
      console.error(e);
    }
  }
  async setPan(i: number, v: number): Promise<void> {
    const c = Math.min(1, Math.max(-1, v));
    this.pans = { ...this.pans, [i]: c };
    try {
      await invoke('audio_set_pan', { ch: i, value: c });
    } catch (e) {
      console.error(e);
    }
  }
  /** `v` is the master fader THROW (0..1); the engine gets the tapered linear gain. */
  async setMaster(v: number): Promise<void> {
    const c = Math.min(1, Math.max(0, v));
    this.masterGain = c;
    try {
      await invoke('audio_set_master', { value: this.throwToLinear(c) });
    } catch (e) {
      console.error(e);
    }
  }
  /** Click a track row: select it (mixer scrolls to its strip), auto-clear ~2s. */
  selectTrack(i: number): void {
    this.selTrack = i;
    if (this.#selTrackTimer) clearTimeout(this.#selTrackTimer);
    this.#selTrackTimer = setTimeout(() => {
      this.#selTrackTimer = null;
      this.selTrack = null;
    }, 2000);
  }

  // ---- new session -----------------------------------------------------

  openNew(): void {
    this.nw = { name: '', slot: this.cardLabel.startsWith('SD-B') ? 'SD-B' : 'SD-A', rate: '48 kHz' };
    this.newError = '';
    this.creating = false;
    this.showNew = true;
  }
  closeNew(): void {
    if (this.creating) return;
    this.showNew = false;
  }
  setNew(patch: Partial<NewSessionOpts>): void {
    this.nw = { ...this.nw, ...patch };
  }

  // ---- link another card (64-ch) ---------------------------------------

  async openLink(): Promise<void> {
    const s = this.sel;
    if (!s) return;
    this.linkCandidates = [];
    this.showLink = true;
    try {
      this.linkCandidates = await invoke<LinkCandidate[]>('link_candidates', {
        folder: s.folder_name,
        excludePath: this.#resolveXliveDir(),
        rate: s.sample_rate,
      });
    } catch (e) {
      console.error('link_candidates failed', e);
    }
  }
  closeLink(): void {
    this.showLink = false;
  }
  /** Pair the open card with `c` as its other half; reloads peaks + audio (64-ch). */
  linkTo(c: LinkCandidate): void {
    // Use the partner's real channel count (8/16/32), not an assumed 32.
    const ch = c.channels > 0 ? c.channels : (this.sel?.channels ?? 32);
    this.linkB = { path: c.path, label: c.slot, channels: ch };
    this.showLink = false;
  }
  detachLink(): void {
    this.linkB = null;
  }
  /** Manually pick the partner X_LIVE folder via the native dialog. */
  async browseLink(): Promise<void> {
    try {
      const dir = await openDialog({ directory: true, title: 'Select the partner X_LIVE folder' });
      if (typeof dir !== 'string') return;
      const sep = dir.includes('\\') ? '\\' : '/';
      const path = /x_live$/i.test(dir.replace(/[\\/]+$/, '')) ? dir : dir + sep + 'X_LIVE';
      this.linkB = { path, label: 'Folder', channels: this.sel?.channels ?? 32 };
      this.showLink = false;
    } catch (e) {
      console.error('browseLink failed', e);
    }
  }

  /** Resolve the open card's X_LIVE directory (append it if `cardPath` is a parent). */
  #resolveXliveDir(): string {
    const p = this.cardPath.replace(/[\\/]+$/, '');
    if (/x_live$/i.test(p)) return p;
    const sep = p.includes('\\') ? '\\' : '/';
    return p + sep + 'X_LIVE';
  }

  /**
   * Synthesise a small test session (3 s, 32-ch tone) into the open card's
   * X_LIVE folder — the physical test-run step. On success, refresh the list
   * and select the new session so it shows up immediately.
   */
  async createSession(): Promise<void> {
    if (this.creating) return;
    this.creating = true;
    this.newError = '';
    const now = new Date();
    try {
      const res = await invoke<{ folder: string; folder_name: string }>('create_session', {
        req: {
          xliveDir: this.#resolveXliveDir(),
          channels: this.sel?.channels ?? 32,
          sampleRate: this.nw.rate === '44.1 kHz' ? 44100 : 48000,
          seconds: 3,
          year: now.getFullYear(),
          month: now.getMonth() + 1,
          day: now.getDate(),
          hour: now.getHours(),
          minute: now.getMinutes(),
          second: now.getSeconds(),
          toneHz: 440,
        },
      });
      const name = this.nw.name.trim();
      if (name) {
        this.names = { ...this.names, [res.folder_name]: name };
        this.#persistNames();
      }
      this.showNew = false;
      await this.load();
      this.selId = res.folder_name;
    } catch (e) {
      this.newError = String(e);
    } finally {
      this.creating = false;
    }
  }

  // ---- export ----------------------------------------------------------

  openExport(): void {
    if (!this.exp.dest) this.exp = { ...this.exp, dest: this.#defaultExportDest() };
    // Default the marker range to the first and last marker; drop a stale
    // 'markers' range if there aren't two markers to bound it.
    const last = Math.max(0, this.markers.length - 1);
    const range = this.exp.range === 'markers' && this.markers.length < 2 ? 'whole' : this.exp.range;
    this.exp = { ...this.exp, progress: null, done: false, range, mFrom: 0, mTo: last };
    this.exportError = '';
    this.etaSecs = null;
    this.showExport = true;
  }
  closeExport(): void {
    this.showExport = false;
    this.#stopEta();
    this.exp = { ...this.exp, progress: null, done: false };
  }
  setExp(patch: Partial<ExportOpts>): void {
    this.exp = { ...this.exp, ...patch };
  }
  /**
   * Start/end fractions (0..1) for `range: 'markers'` — the two chosen markers,
   * ordered, falling back to the whole session if there aren't two markers.
   */
  get expMarkerRange(): { from: number; to: number } {
    const m = this.markers;
    if (m.length < 2) return { from: 0, to: 1 };
    const a = m[Math.min(this.exp.mFrom, m.length - 1)] ?? 0;
    const b = m[Math.min(this.exp.mTo, m.length - 1)] ?? 1;
    return a <= b ? { from: a, to: b } : { from: b, to: a };
  }
  toggleCh(i: number): void {
    const chOff = { ...this.exp.chOff, [i]: !this.exp.chOff[i] };
    this.exp = { ...this.exp, chOff };
  }
  chAll(): void {
    this.exp = { ...this.exp, chOff: {} };
  }
  chNone(): void {
    const chOff: Record<number, boolean> = {};
    // Use the EFFECTIVE channel count (doubled when a card is linked), not just
    // the primary session's, so None covers the partner half too.
    for (let i = 0; i < this.channelCount; i++) chOff[i] = true;
    this.exp = { ...this.exp, chOff };
  }
  async browseDest(): Promise<void> {
    try {
      const dir = await openDialog({ directory: true, title: 'Choose export destination' });
      if (typeof dir === 'string') this.setExp({ dest: dir });
    } catch (e) {
      console.error('browseDest failed', e);
    }
  }
  /** A sensible default destination: a sibling folder next to the open card. */
  #defaultExportDest(): string {
    const p = this.cardPath.replace(/[\\/]+$/, '');
    const sep = p.includes('\\') ? '\\' : '/';
    const idx = Math.max(p.lastIndexOf('\\'), p.lastIndexOf('/'));
    let parent = idx > 0 ? p.slice(0, idx) : p;
    if (/^[A-Za-z]:$/.test(parent)) parent += '\\';
    return parent + (parent.endsWith(sep) ? '' : sep) + 'XLive-Export';
  }

  /** Build and run the export; progress arrives via the `export-progress` event. */
  async runExport(): Promise<void> {
    const s = this.sel;
    if (!s) return;
    const channels: number[] = [];
    const names: string[] = [];
    // Iterate the EFFECTIVE channel count (64 when a card is linked), so the
    // partner half is included — not just the primary session's channels.
    for (let i = 0; i < this.channelCount; i++) {
      if (this.exp.chOff[i]) continue;
      if (this.exp.unmutedOnly && this.muted[i]) continue;
      channels.push(i);
      names.push(this.exp.useNames ? this.trackName(i, 'Ch ' + (i + 1)) : 'ch_' + (i + 1));
    }
    if (channels.length === 0) {
      this.exportError = 'No channels selected.';
      return;
    }
    // Resolve the export window from the chosen range.
    let startFrac = 0;
    let endFrac = 1;
    if (this.exp.range === 'sel') {
      startFrac = this.selStart;
      endFrac = this.selEnd;
    } else if (this.exp.range === 'markers') {
      const r = this.expMarkerRange;
      startFrac = r.from;
      endFrac = r.to;
    }
    this.exp = { ...this.exp, progress: 0, done: false };
    this.exportError = '';
    this.#startEta();
    try {
      const res = await invoke<{ files: string[]; dest: string; count: number }>('export_session', {
        req: {
          path: s.path,
          dest: this.exp.dest,
          layout: this.exp.layout,
          bit: Number(this.exp.bit),
          startFrac,
          endFrac,
          channels,
          names,
          multiName: this.titleOf(s) || s.folder_name,
          cue: this.exp.cue ? this.markers : null,
          linkPath: this.linkSessionPath,
        },
      });
      this.#stopEta();
      this.exp = { ...this.exp, progress: 100, done: true, dest: res.dest };
    } catch (e) {
      this.#stopEta();
      this.exportError = String(e);
      this.exp = { ...this.exp, progress: null, done: false };
    }
  }

  /** Begin timing the export for the live ETA. */
  #startEta(): void {
    this.expStartedAt = Date.now();
    this.expTotalEst = 0;
    this.etaSecs = null;
    if (this.#etaTimer) clearInterval(this.#etaTimer);
    // Tick once a second so the remaining-time counts down smoothly between the
    // (whole-percent, ~coarse) backend progress events.
    this.#etaTimer = setInterval(() => {
      const pct = this.exp.progress ?? 0;
      if (this.expTotalEst <= 0 || pct <= 0 || pct >= 100) return;
      const elapsed = Date.now() - this.expStartedAt;
      this.etaSecs = Math.max(0, Math.round((this.expTotalEst - elapsed) / 1000));
    }, 1000);
  }
  #stopEta(): void {
    if (this.#etaTimer) {
      clearInterval(this.#etaTimer);
      this.#etaTimer = null;
    }
    this.etaSecs = null;
  }
  /** Re-estimate the total export time from a fresh progress sample (% done). */
  #updateEta(pct: number): void {
    if (this.expStartedAt === 0 || pct <= 0) return;
    // Linear extrapolation, recomputed on each percent; the ticker then counts
    // down from it. Fixing the estimate per-sample (not per-tick) avoids the
    // "counts up between ticks" artefact of recomputing from a stale percent.
    this.expTotalEst = ((Date.now() - this.expStartedAt) * 100) / pct;
  }

  openCtx(folder: string, x: number, y: number): void {
    this.ctx = { folder, x, y };
  }
  closeCtx(): void {
    this.ctx = null;
  }

  openRename(folder: string): void {
    this.ctx = null;
    this.renameTarget = folder;
    this.renameVal = this.names[folder] ?? '';
  }
  closeRename(): void {
    this.renameTarget = null;
  }
  commitRename(): void {
    const folder = this.renameTarget;
    if (folder) {
      this.names = { ...this.names, [folder]: this.renameVal.trim() };
      this.#persistNames();
    }
    this.renameTarget = null;
  }

  /** App-local hide of a session — does NOT touch the card on disk. */
  deleteSession(folder: string): void {
    this.ctx = null;
    this.deleted = { ...this.deleted, [folder]: true };
    if (this.selId === folder) {
      void this.stop();
      this.selId = this.sorted[0]?.folder_name ?? null;
    }
  }

  /** Open the session's X_LIVE folder in the OS file manager. */
  async revealSession(folder: string): Promise<void> {
    this.ctx = null;
    const s = this.sessions.find((x) => x.folder_name === folder);
    if (!s) return;
    try {
      await revealItemInDir(s.path);
    } catch (e) {
      console.error('reveal failed', e);
    }
  }

  /** Copy a session into a new timestamped folder on the same card (new id). */
  async duplicateSession(folder: string): Promise<void> {
    this.ctx = null;
    const s = this.sessions.find((x) => x.folder_name === folder);
    if (!s) return;
    const now = new Date();
    try {
      const res = await invoke<{ folder: string; folder_name: string }>('duplicate_session', {
        req: {
          srcPath: s.path,
          year: now.getFullYear(),
          month: now.getMonth() + 1,
          day: now.getDate(),
          hour: now.getHours(),
          minute: now.getMinutes(),
          second: now.getSeconds(),
        },
      });
      const base = this.names[folder] ?? s.started;
      this.names = { ...this.names, [res.folder_name]: base + ' copy' };
      this.#persistNames();
      await this.load();
      this.selId = res.folder_name;
    } catch (e) {
      console.error('duplicate failed', e);
      this.error = String(e);
    }
  }

  #loadNames(): void {
    try {
      this.names = JSON.parse(localStorage.getItem('xlive.names') ?? '{}');
    } catch {
      this.names = {};
    }
  }
  #persistNames(): void {
    try {
      localStorage.setItem('xlive.names', JSON.stringify(this.names));
    } catch {
      /* ignore */
    }
  }

  /**
   * On session change: decode the full-session envelope ONCE (with the
   * shimmer), reset zoom/selection, then render by slicing it. Re-selecting a
   * session whose base is still cached is instant (no fetch).
   */
  async loadPeaks(): Promise<void> {
    const s = this.sel;
    if (!s) {
      this.#cancelPeaks();
      this.#baseLoadedFor = null;
      this.peakMin = [];
      this.peakMax = [];
      this.baseMin = [];
      this.baseMax = [];
      this.peaksFor = null;
      this.baseFor = null;
      return;
    }
    // Dedupe on a non-reactive field so this method (run inside the session
    // $effect) never reads view/peak state — otherwise zooming would re-fire
    // the effect and reset the view. Same session already loaded → nothing.
    // Key by session + link partner, so linking/detaching reloads the envelope
    // (the linked one has 64 rows). Reading linkB couples to link changes (a
    // wanted reload) but NOT to view state, so zooming still won't reset.
    const target = s.folder_name;
    const linkPath = this.linkSessionPath;
    const loadKey = `${target}|${linkPath ?? ''}`;
    if (this.#baseLoadedFor === loadKey) return;
    const sig = `${s.total_frames}:${s.total_bytes}|${linkPath ?? ''}`;
    // New session: reset the view + clear the old waveform.
    this.viewStart = 0;
    this.viewSpan = 1;
    this.selStart = 0;
    this.selEnd = 1;
    // Cache hit → render instantly, no decode (re-visiting a session is free).
    const cached = this.#baseCache.get(loadKey);
    if (cached && cached.sig === sig) {
      // No new scan will supersede a prior in-flight decode here, so stop it.
      this.#cancelPeaks();
      this.#baseLoadedFor = loadKey;
      this.baseMin = cached.min;
      this.baseMax = cached.max;
      this.baseFor = target;
      this.#sliceView(0, 1);
      // Refresh LRU recency.
      this.#baseCache.delete(loadKey);
      this.#baseCache.set(loadKey, cached);
      this.#armExactUpgrade(null); // background exact-swap disabled (caused a visible jump)
      return;
    }
    this.#baseLoadedFor = loadKey;
    // Pre-allocate the full envelope (zeros) so streamed `peaks-chunk` batches
    // can fill it column-by-column. peakMin/peakMax stay empty until the first
    // chunk lands, so the shimmer shows until there's something to paint.
    const token = ++this.#peaksToken;
    const totalCh = this.channelCount;
    this.baseMin = Array.from({ length: totalCh }, () => new Array<number>(BASE_COLUMNS).fill(0));
    this.baseMax = Array.from({ length: totalCh }, () => new Array<number>(BASE_COLUMNS).fill(0));
    this.peakMin = [];
    this.peakMax = [];
    this.baseFor = target;
    this.peaksProgress = 0;
    this.computing = true;
    try {
      const r = await invoke<PeaksReply>('session_peaks', {
        // Full resolution for both single and linked; the backend picks the
        // read strategy per medium (exact on SSD, representative on SD/HDD).
        token,
        path: s.path,
        columns: BASE_COLUMNS,
        linkPath,
        exact: false,
      });
      if (this.sel?.folder_name !== target || this.#peaksToken !== token || r.cancelled) {
        // Superseded (newer token) or cancelled (backend bailed): the result is
        // incomplete — never apply or cache it. Clear the dedupe latch so a
        // re-select of this session decodes afresh instead of being deduped.
        if (r.cancelled && this.#baseLoadedFor === loadKey) this.#baseLoadedFor = null;
        return;
      }
      // Authoritative full result (identical to the streamed chunks, but the
      // source of truth for the cache) + a final slice at the current view.
      this.baseMin = r.min;
      this.baseMax = r.max;
      this.baseFor = target;
      this.#sliceView(this.viewStart, this.viewSpan);
      // Cache it (LRU-cap to a few sessions to bound memory).
      this.#baseCache.set(loadKey, { min: r.min, max: r.max, sig, exact: !r.approximate });
      if (this.#baseCache.size > 8) {
        const oldest = this.#baseCache.keys().next().value;
        if (oldest !== undefined) this.#baseCache.delete(oldest);
      }
      // No background "upgrade to exact" pass: the subsample now carries enough
      // coverage to render accurately, and a later swap caused a visible jump.
      this.#armExactUpgrade(null);
    } catch (e) {
      console.error('session_peaks failed', e);
      this.#baseLoadedFor = null; // allow a retry
    } finally {
      if (this.sel?.folder_name === target) this.computing = false;
    }
  }

  /**
   * Set (or clear) the pending exact-upgrade job and try to run it now. The job
   * only runs while idle (not playing, editor open, session unchanged), so the
   * background exact read never competes with playback for a slow card.
   */
  #armExactUpgrade(job: { path: string; target: string; loadKey: string; sig: string; linkPath: string | null } | null): void {
    this.#exact = job;
    this.#runExactIfIdle();
  }

  #runExactIfIdle(): void {
    const e = this.#exact;
    if (!e || this.#exactRunning || this.playing || this.view !== 'editor') return;
    if (this.sel?.folder_name !== e.target) {
      this.#exact = null;
      return;
    }
    void this.#upgradeExact(e);
  }

  /**
   * Background pass that re-reads the session EXACTLY (sequential) and swaps the
   * representative envelope for the precise one, silently (no shimmer/bar). Its
   * streamed chunks sharpen the waveform in place; the final result re-caches as
   * exact. Cancelled (token bumped + `cancel_peaks`) if playback starts, leaving
   * the job pending to retry on pause/stop.
   */
  async #upgradeExact(e: { path: string; target: string; loadKey: string; sig: string; linkPath: string | null }): Promise<void> {
    this.#exactRunning = true;
    const token = ++this.#peaksToken;
    try {
      const r = await invoke<PeaksReply>('session_peaks', {
        token,
        path: e.path,
        columns: BASE_COLUMNS,
        linkPath: e.linkPath,
        exact: true,
      });
      if (this.#peaksToken !== token || this.sel?.folder_name !== e.target) return; // cancelled/superseded
      this.baseMin = r.min;
      this.baseMax = r.max;
      this.baseFor = e.target;
      this.#sliceView(this.viewStart, this.viewSpan);
      this.#baseCache.set(e.loadKey, { min: r.min, max: r.max, sig: e.sig, exact: true });
      this.#exact = null; // upgraded — done
    } catch {
      // Cancelled (playback started) or failed → keep #exact set so it retries.
    } finally {
      this.#exactRunning = false;
      // The run has fully settled; if it was cancelled/superseded but is still
      // pending and we're idle again, restart it (guards prevent overlap).
      this.#runExactIfIdle();
    }
  }

  /** Stop the background exact pass (e.g. playback started); keep it pending. */
  #cancelExactUpgrade(): void {
    if (!this.#exactRunning) return;
    const token = ++this.#peaksToken; // invalidate the upgrade's chunks/result
    void invoke('cancel_peaks', { token }).catch(() => {});
  }

  /**
   * A batch of freshly-decoded columns arrived: write them into the pre-sized
   * base envelope (offset to the right channel rows) and coalesce a re-slice so
   * the timeline paints the new region within one frame.
   */
  #onPeaksChunk(p: { token: number; ch_from: number; from: number; min: number[][]; max: number[][] }): void {
    // Token-only gate: applies to both the initial scan and the silent
    // background exact upgrade (which runs with `computing` false).
    if (p.token !== this.#peaksToken) return;
    const cols = p.min[0]?.length ?? 0;
    if (cols === 0) return;
    for (let i = 0; i < p.min.length; i++) {
      const row = p.ch_from + i;
      const dstLo = this.baseMin[row];
      const dstHi = this.baseMax[row];
      if (!dstLo || !dstHi) continue;
      const srcLo = p.min[i];
      const srcHi = p.max[i];
      for (let x = 0; x < cols; x++) {
        dstLo[p.from + x] = srcLo[x];
        dstHi[p.from + x] = srcHi[x];
      }
    }
    // Repaint progressively only for the INITIAL decode (computing). The silent
    // background exact upgrade also streams chunks into the base, but the
    // waveform is already painted, so re-slicing every batch would just churn
    // redraws (esp. on a fast SSD) — #upgradeExact does one final slice instead.
    if (this.computing && this.#chunkRaf == null) {
      this.#chunkRaf = requestAnimationFrame(() => {
        this.#chunkRaf = null;
        this.#sliceView(this.viewStart, this.viewSpan);
      });
    }
  }

  /**
   * Stop any in-flight peak decode that nothing else will supersede (leaving a
   * project, or selecting a cached session that issues no new scan). Bumps the
   * token so stale chunks/progress are ignored, and tells the backend to abandon
   * the scan so it stops churning the (slow) card. Also drops any pending
   * background exact upgrade.
   */
  #cancelPeaks(): void {
    const token = ++this.#peaksToken;
    this.computing = false;
    this.#exact = null;
    // Pass the freshly-bumped token: the backend raises its active slot with
    // fetch_max, so this can only cancel OLDER scans, never a newer one.
    void invoke('cancel_peaks', { token }).catch(() => {});
  }

  /** Render `[vs, vs+span]` by resampling the cached base envelope (min-of-mins, max-of-maxes). */
  #sliceView(vs: number, span: number): void {
    const N = this.baseMax[0]?.length ?? 0;
    if (N === 0) {
      this.peakMin = [];
      this.peakMax = [];
      return;
    }
    const D = DISPLAY_COLUMNS;
    const lo: number[][] = [];
    const hi: number[][] = [];
    for (let ch = 0; ch < this.baseMax.length; ch++) {
      const srcLo = this.baseMin[ch];
      const srcHi = this.baseMax[ch];
      const oLo = new Array<number>(D);
      const oHi = new Array<number>(D);
      for (let x = 0; x < D; x++) {
        let i0 = Math.floor((vs + (x / D) * span) * N);
        let i1 = Math.ceil((vs + ((x + 1) / D) * span) * N);
        if (i0 < 0) i0 = 0;
        if (i1 > N) i1 = N;
        if (i1 <= i0) i1 = Math.min(N, i0 + 1);
        let mn = 0;
        let mx = 0;
        for (let i = i0; i < i1; i++) {
          if (srcHi[i] > mx) mx = srcHi[i];
          if (srcLo[i] < mn) mn = srcLo[i];
        }
        oLo[x] = mn;
        oHi[x] = mx;
      }
      lo.push(oLo);
      hi.push(oHi);
    }
    this.peakMin = lo;
    this.peakMax = hi;
    this.peaksFor = this.baseFor;
  }

  /**
   * Background detail refine: when zoomed in far enough that the base envelope
   * is being upscaled, fetch a high-detail recompute for the exact view and
   * swap it in silently (no shimmer, old waveform stays until it lands).
   */
  #scheduleRefine(): void {
    if (this.#viewTimer) clearTimeout(this.#viewTimer);
    const N = this.baseMax[0]?.length ?? 0;
    // Base detail across the view ≈ N·span source columns. Only sharpen once
    // that drops below REFINE_MIN_BASE_COLS (deep zoom); otherwise the slice is
    // already crisp and swapping would just cause a visible pop.
    if (N === 0 || N * this.viewSpan >= REFINE_MIN_BASE_COLS) return;
    const seq = ++this.#refineSeq;
    this.#viewTimer = setTimeout(() => {
      this.#viewTimer = null;
      void this.#refineView(seq);
    }, 200);
  }

  async #refineView(seq: number): Promise<void> {
    const s = this.sel;
    if (!s) return;
    const startFrac = this.viewStart;
    const endFrac = Math.min(1, this.viewStart + this.viewSpan);
    try {
      const r = await invoke<PeaksReply>('session_peaks_range', {
        // Share the current decode token so leaving the project / a newer scan
        // cancels this refine's card read too.
        token: this.#peaksToken,
        path: s.path,
        columns: DISPLAY_COLUMNS,
        startFrac,
        endFrac,
        linkPath: this.linkSessionPath,
      });
      // Ignore if a newer view (or session) superseded this refine.
      if (seq !== this.#refineSeq || this.sel?.folder_name !== s.folder_name) return;
      this.peakMin = r.min;
      this.peakMax = r.max;
    } catch (e) {
      console.error('session_peaks_range (refine) failed', e);
    }
  }

  // ---- zoom / pan -------------------------------------------------------

  /** Set the zoom window (1×–80×): slice the cache instantly, refine on settle. */
  setView(start: number, span: number): void {
    const sp = Math.min(1, Math.max(1 / 80, span));
    const st = Math.min(1 - sp, Math.max(0, start));
    if (st === this.viewStart && sp === this.viewSpan) return;
    this.viewStart = st;
    this.viewSpan = sp;
    this.#sliceView(st, sp); // instant — no disk read, no shimmer
    this.#scheduleRefine(); // sharpen detail at high zoom, silently
  }

  #zoomAround(center: number, factor: number): void {
    const span = this.viewSpan * factor;
    this.setView(center - span / 2, span);
  }
  zoomIn(): void {
    // Zoom around the playhead so you close in on where you are, not the middle
    // of the current window. setView clamps, so an edge playhead stays in view.
    this.#zoomAround(this.frac, 0.6);
  }
  zoomOut(): void {
    this.#zoomAround(this.frac, 1 / 0.6);
  }
  zoomFit(): void {
    this.setView(0, 1);
  }

  // ---- selection / loop region -----------------------------------------

  setSelStart(f: number): void {
    this.selStart = Math.min(this.selEnd - 0.001, Math.max(0, f));
    this.#syncLoopRegion();
  }
  setSelEnd(f: number): void {
    this.selEnd = Math.max(this.selStart + 0.001, Math.min(1, f));
    this.#syncLoopRegion();
  }
  moveSelTo(start: number): void {
    const w = this.selEnd - this.selStart;
    const s = Math.min(1 - w, Math.max(0, start));
    this.selStart = s;
    this.selEnd = s + w;
    this.#syncLoopRegion();
  }
  setSelDragging(b: boolean): void {
    this.selDragging = b;
  }

  // ---- inline track-name editing ---------------------------------------

  /** Resolve a channel's display name (custom override, else the base name). */
  trackName(i: number, base: string): string {
    const n = this.trackNames[i];
    return n != null && n !== '' ? n : base;
  }
  startTrackRename(i: number, current: string): void {
    this.editingTrack = i;
    this.trackNameVal = current;
  }
  commitTrackRename(): void {
    const i = this.editingTrack;
    if (i != null) {
      this.trackNames = { ...this.trackNames, [i]: this.trackNameVal.trim() };
    }
    this.editingTrack = null;
  }
  cancelTrackRename(): void {
    this.editingTrack = null;
  }

  /** Create/replace the backend playback engine for the selected session. */
  async loadAudio(): Promise<void> {
    const s = this.sel;
    if (!s) return;
    // Key by session + link partner so linking/detaching rebuilds the engine
    // (64-ch when linked). Reading linkB couples to link changes, not the view.
    const linkPath = this.linkSessionPath;
    const audioKey = `${s.folder_name}|${linkPath ?? ''}`;
    if (this.#audioFor === audioKey) return;
    const target = audioKey;
    const seq = ++this.#audioLoadSeq;
    this.#stopPoll();
    this.playing = false;
    this.frac = 0;
    this.audioError = '';
    try {
      await invoke('audio_load', { path: s.path, linkPath });
      if (seq !== this.#audioLoadSeq) return; // a newer load superseded this one
      this.#audioFor = target;
      // The fresh engine starts at unity gain / centre pan — reset the mixer
      // store to match (a mix is per-recording; mute/solo persist, levels don't).
      this.gains = {};
      this.pans = {};
      this.masterGain = 0.75;
      // Re-apply current mute/solo to the freshly-created engine.
      for (const [k, v] of Object.entries(this.muted)) {
        if (v) await invoke('audio_set_mute', { ch: Number(k), value: true });
      }
      for (const [k, v] of Object.entries(this.soloed)) {
        if (v) await invoke('audio_set_solo', { ch: Number(k), value: true });
      }
      // Now idle on the new session → run any pending bg exact upgrade.
      this.#runExactIfIdle();
    } catch (e) {
      if (seq === this.#audioLoadSeq) {
        this.#audioFor = null; // let a later attempt for the same session retry
        this.audioError = String(e);
      }
      console.error('audio_load failed', e);
    }
  }

  select(id: string): void {
    this.selId = id;
    if (!this.playing) this.frac = 0;
  }

  async togglePlay(): Promise<void> {
    if (this.playing) {
      this.playing = false;
      this.#stopPoll();
      this.#clearLevels();
      this.#runExactIfIdle(); // idle again → resume any pending bg exact upgrade
      try {
        await invoke('audio_pause');
      } catch (e) {
        console.error(e);
      }
    } else {
      // Don't let a background exact read compete with playback for the card.
      this.#cancelExactUpgrade();
      if (this.frac >= 0.999) {
        this.frac = 0;
        try {
          await invoke('audio_seek', { frac: 0 });
        } catch {
          /* ignore */
        }
      }
      this.playing = true;
      this.#startPoll();
      try {
        await invoke('audio_play');
      } catch (e) {
        console.error(e);
      }
    }
  }

  async stop(): Promise<void> {
    this.playing = false;
    this.frac = 0;
    this.#stopPoll();
    this.#clearLevels();
    this.#runExactIfIdle(); // idle again → resume any pending bg exact upgrade
    try {
      await invoke('audio_stop');
    } catch (e) {
      console.error(e);
    }
  }

  async seek(f: number): Promise<void> {
    const c = Math.min(1, Math.max(0, f));
    this.frac = c;
    try {
      await invoke('audio_seek', { frac: c });
    } catch (e) {
      console.error(e);
    }
  }

  rewind(): void {
    void this.seek(this.frac - 0.05);
  }

  forward(): void {
    void this.seek(this.frac + 0.05);
  }

  #startPoll(): void {
    this.#stopPoll();
    this.#poll = setInterval(async () => {
      try {
        const st = await invoke<{
          position: number;
          playing: boolean;
          levels: number[];
          master_l: number;
          master_r: number;
        }>('audio_state');
        this.frac = st.position;
        this.levels = st.levels ?? [];
        this.masterLevel = { l: st.master_l ?? 0, r: st.master_r ?? 0 };
        if (!st.playing) {
          this.playing = false;
          this.#stopPoll();
          this.#clearLevels();
        }
      } catch {
        /* ignore transient errors */
      }
    }, 40);
  }

  #stopPoll(): void {
    if (this.#poll != null) {
      clearInterval(this.#poll);
      this.#poll = null;
    }
  }
  /** Drop live meter levels so the meters fall back to the playhead envelope. */
  #clearLevels(): void {
    this.levels = [];
    this.masterLevel = { l: 0, r: 0 };
  }

  toggleWaveFit(): void {
    this.waveFit = !this.waveFit;
  }
  toggleWaveDb(): void {
    this.waveDb = !this.waveDb;
  }

  async toggleMute(i: number): Promise<void> {
    const v = !this.muted[i];
    this.muted = { ...this.muted, [i]: v };
    try {
      await invoke('audio_set_mute', { ch: i, value: v });
    } catch (e) {
      console.error(e);
    }
  }

  async toggleSolo(i: number): Promise<void> {
    const v = !this.soloed[i];
    this.soloed = { ...this.soloed, [i]: v };
    try {
      await invoke('audio_set_solo', { ch: i, value: v });
    } catch (e) {
      console.error(e);
    }
  }

  addMarker(): void {
    const id = this.sel?.folder_name;
    if (!id) return;
    const cur = this.markersBySession[id] ?? [];
    if (cur.includes(this.frac)) return;
    this.markersBySession = {
      ...this.markersBySession,
      [id]: [...cur, this.frac].sort((a, b) => a - b),
    };
  }

  deleteMarker(f: number): void {
    const id = this.sel?.folder_name;
    if (!id) return;
    const cur = this.markersBySession[id] ?? [];
    this.markersBySession = { ...this.markersBySession, [id]: cur.filter((x) => x !== f) };
  }

  rename(): void {
    const s = this.sel;
    if (!s) return;
    const cur = this.names[s.folder_name] ?? '';
    const v = window.prompt(
      `Session name (embedded in the session — the ${s.folder_name} folder is unchanged):`,
      cur,
    );
    if (v != null) this.names = { ...this.names, [s.folder_name]: v };
  }
}

export const app = new AppState();

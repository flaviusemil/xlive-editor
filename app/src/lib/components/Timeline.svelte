<script lang="ts">
  import { app } from '$lib/state.svelte';
  import { fmt, fmtH, pad, levelToMeterPct } from '$lib/format';
  import { drawPeaks } from '$lib/waveform';

  const GUTTER = 168;
  let bodyEl: HTMLDivElement;
  let ovEl: HTMLDivElement;

  // Per-handle release/hover choreography. On release/leave, a handle slides
  // out to clear its neighbour (markers panel for the end handle; the corner
  // gutter for the start handle), flips its z-index at the far point, then
  // slides back — so it reads as sliding UNDER. Hovering plays the inverse:
  // emerge ON TOP. Only near the edge, where the handle actually overlaps.
  type Side = 'start' | 'end';
  let hx = $state<{ start: number; end: number }>({ start: 0, end: 0 }); // transform offset px
  let hz = $state<{ start: number | null; end: number | null }>({ start: null, end: null }); // z override
  let hov = $state<{ start: boolean; end: boolean }>({ start: false, end: false });
  const hTimer: Record<Side, ReturnType<typeof setTimeout> | null> = { start: null, end: null };

  function cancelAnim(s: Side): void {
    if (hTimer[s]) {
      clearTimeout(hTimer[s]!);
      hTimer[s] = null;
    }
    hx[s] = 0;
    hz[s] = null;
  }
  /** `toRaised`: true = emerge on top (hover); false = tuck underneath (release/leave). */
  function playAnim(s: Side, toRaised: boolean): void {
    if (hTimer[s]) clearTimeout(hTimer[s]!);
    const clear = s === 'end' ? -8 : 8; // slide away from the neighbour (subtle)
    hz[s] = toRaised ? 1 : 8; // pre-flip z (peek starts under; tuck starts on top)
    hx[s] = clear;
    hTimer[s] = setTimeout(() => {
      hz[s] = toRaised ? 8 : 1; // flip at the far point
      hx[s] = 0; // slide back — under (tuck) or over (peek)
      hTimer[s] = setTimeout(() => {
        hz[s] = null;
        hTimer[s] = null;
      }, 220);
    }, 170); // ≈ the .16s slide transition, so z flips at the far point
  }
  /** A handle only overlaps its neighbour (worth animating) right at the edge. */
  function handleNear(s: Side): boolean {
    return s === 'end' ? sOutV > 0.985 : sInV >= 0 && sInV < 0.015;
  }
  function onHandleEnter(s: Side): void {
    if (app.selDragging || hov[s] || !handleNear(s)) return;
    hov[s] = true;
    playAnim(s, true); // peek out on top
  }
  function onHandleLeave(s: Side): void {
    if (app.selDragging || !hov[s]) return;
    hov[s] = false;
    playAnim(s, false); // tuck back under
  }
  /** Double-click resets the handle to its default edge (start→0, end→1). */
  function resetHandle(s: Side): void {
    cancelAnim(s);
    hov[s] = false;
    if (s === 'start') app.setSelStart(0);
    else app.setSelEnd(1);
  }

  // ---- view mapping ----
  const n = $derived(app.channelCount);
  const phVis = $derived(app.viewSpan > 0 ? (app.frac - app.viewStart) / app.viewSpan : 0);
  const playheadShow = $derived(phVis >= 0 && phVis <= 1);
  const playheadAbs = $derived(
    'calc(168px + (100% - 168px) * ' + Math.min(1, Math.max(0, phVis)) + ')',
  );
  const ticks = $derived(
    Array.from({ length: 9 }, (_, i) => {
      const vis = i / 8;
      const absF = app.viewStart + vis * app.viewSpan;
      return { left: vis * 100 + '%', label: fmt(absF * app.duration) };
    }),
  );

  // ---- selection (mapped to the view) ----
  const sInV = $derived((app.selStart - app.viewStart) / app.viewSpan);
  const sOutV = $derived((app.selEnd - app.viewStart) / app.viewSpan);
  const clamp01 = (x: number) => Math.max(0, Math.min(1, x));
  const absCalc = (vis: number) => 'calc(168px + (100% - 168px) * ' + vis + ')';
  const selStartAbs = $derived(absCalc(clamp01(sInV)));
  const selEndAbs = $derived(absCalc(clamp01(sOutV)));
  const selWidthAbs = $derived('calc((100% - 168px) * ' + Math.max(0, clamp01(sOutV) - clamp01(sInV)) + ')');
  const selMidAbs = $derived(absCalc((clamp01(sInV) + clamp01(sOutV)) / 2));
  const selDurStr = $derived(fmt((app.selEnd - app.selStart) * app.duration) + (app.loop ? '  ⟲' : ''));

  // ---- meters ----
  // Live engine level (dB scale) while playing; rests at 0 when stopped/paused —
  // a meter reflects output, not a preview, so pausing settles rather than jumps.
  function meterPct(i: number): string {
    if (!app.playing || !app.levels.length) return '0%';
    return levelToMeterPct(app.levels[i] ?? 0);
  }

  // Click a track row → select it; if the mixer is open, scroll its strip in.
  function selectAndReveal(i: number): void {
    app.selectTrack(i);
    if (app.mixerOpen) {
      requestAnimationFrame(() => {
        document
          .querySelector(`[data-strip="${i}"]`)
          ?.scrollIntoView({ behavior: 'smooth', inline: 'center', block: 'nearest' });
      });
    }
  }

  function drawAll(): void {
    document.querySelectorAll('canvas[data-wave]').forEach((cv) => {
      const row = Number((cv as HTMLElement).dataset.row ?? 0);
      drawPeaks(cv as HTMLCanvasElement, app.peakMin[row], app.peakMax[row], app.waveFit, app.waveDb);
    });
  }

  // Redraw on data / view / mode change.
  $effect(() => {
    void app.peakMin;
    void app.peakMax;
    void app.selId;
    void app.waveFit;
    void app.waveDb;
    void app.viewStart;
    void app.viewSpan;
    const raf = requestAnimationFrame(drawAll);
    return () => cancelAnimationFrame(raf);
  });

  // Redraw whenever the timeline body actually changes width — covers window
  // resize, the mixer drawer, AND the markers panel sliding open/closed (whose
  // width animates), so the canvases never stay CSS-stretched/blurry.
  $effect(() => {
    if (!bodyEl) return;
    const ro = new ResizeObserver(() => drawAll());
    ro.observe(bodyEl);
    return () => ro.disconnect();
  });

  // ---- drag helpers ----
  function trackFrac(clientX: number): number {
    if (!bodyEl) return app.viewStart;
    const r = bodyEl.getBoundingClientRect();
    const w = r.width - GUTTER;
    if (w <= 0) return app.viewStart;
    const x = clamp01((clientX - (r.left + GUTTER)) / w);
    return app.viewStart + x * app.viewSpan;
  }
  function ovFrac(clientX: number): number {
    if (!ovEl) return 0;
    const r = ovEl.getBoundingClientRect();
    return clamp01((clientX - r.left) / r.width);
  }
  function drag(e: PointerEvent, onMove: (clientX: number) => void, onUp?: () => void): void {
    e.preventDefault();
    const move = (ev: PointerEvent) => onMove(ev.clientX);
    const up = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      onUp?.();
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    onMove(e.clientX);
  }

  function onScrub(e: PointerEvent) {
    drag(e, (x) => app.seek(trackFrac(x)));
  }
  function onSelStart(e: PointerEvent) {
    e.stopPropagation();
    cancelAnim('start');
    app.setSelDragging(true);
    drag(
      e,
      (x) => app.setSelStart(trackFrac(x)),
      () => {
        app.setSelDragging(false);
        hov.start = false;
        // Only animate the tuck when the handle overlaps its neighbour (edge).
        if (handleNear('start')) playAnim('start', false);
        else cancelAnim('start');
      },
    );
  }
  function onSelEnd(e: PointerEvent) {
    e.stopPropagation();
    cancelAnim('end');
    app.setSelDragging(true);
    drag(
      e,
      (x) => app.setSelEnd(trackFrac(x)),
      () => {
        app.setSelDragging(false);
        hov.end = false;
        if (handleNear('end')) playAnim('end', false);
        else cancelAnim('end');
      },
    );
  }
  function onSelMove(e: PointerEvent) {
    e.stopPropagation();
    app.setSelDragging(true);
    const grab = trackFrac(e.clientX) - app.selStart;
    drag(e, (x) => app.moveSelTo(trackFrac(x) - grab), () => app.setSelDragging(false));
  }
  function onNavJump(e: PointerEvent) {
    drag(e, (x) => app.setView(ovFrac(x) - app.viewSpan / 2, app.viewSpan));
  }
  function onNavPan(e: PointerEvent) {
    e.stopPropagation();
    const start0 = ovFrac(e.clientX);
    const view0 = app.viewStart;
    drag(e, (x) => app.setView(view0 + (ovFrac(x) - start0), app.viewSpan));
  }
  function onNavLeft(e: PointerEvent) {
    e.stopPropagation();
    const right = app.viewStart + app.viewSpan;
    drag(e, (x) => {
      const span = Math.max(1 / 80, right - ovFrac(x));
      app.setView(right - span, span);
    });
  }
  function onNavRight(e: PointerEvent) {
    e.stopPropagation();
    const left = app.viewStart;
    drag(e, (x) => app.setView(left, Math.max(1 / 80, ovFrac(x) - left)));
  }

  // ---- track name inline edit ----
  function focusSelect(node: HTMLInputElement) {
    node.focus();
    node.select();
  }
</script>

<div style="flex:1; display:flex; flex-direction:column; min-width:0;">
  <div bind:this={bodyEl} style="flex:1; min-height:0; position:relative; display:flex; flex-direction:column; overflow:visible;">
    <!-- waveform scaling toggle (true levels vs fit) — sits in the 168px corner -->
    <div style="position:absolute; top:0; left:0; width:168px; height:60px; box-sizing:border-box; z-index:6; display:flex; flex-direction:column; justify-content:center; gap:4px; padding:0 10px; background:#131315; border-right:1px solid #2a2a2e; border-bottom:1px solid #2a2a2e;">
      <div style="font-size:9px; letter-spacing:.06em; text-transform:uppercase; color:#5e5e66;">Waveform</div>
      <div style="display:flex; gap:4px;">
        <button onclick={() => app.toggleWaveFit()} title="View only — never alters the audio. TRUE = real levels; FIT = scale each channel to its own peak." style="flex:1; cursor:pointer; font:600 10px 'IBM Plex Mono',monospace; padding:3px 5px; border-radius:6px; border:1px solid #34343a; background:#222226; color:{app.waveFit ? '#3fbf6f' : '#cfcfd4'};">
          {app.waveFit ? 'FIT' : 'TRUE'}
        </button>
        <button onclick={() => app.toggleWaveDb()} title="View only. LIN = linear amplitude; dB = log scale so quiet channels lift off the centre line." style="flex:1; cursor:pointer; font:600 10px 'IBM Plex Mono',monospace; padding:3px 5px; border-radius:6px; border:1px solid #34343a; background:#222226; color:{app.waveDb ? '#3fbf6f' : '#cfcfd4'};">
          {app.waveDb ? 'dB' : 'LIN'}
        </button>
      </div>
    </div>

    <!-- ruler -->
    <div onpointerdown={onScrub} role="slider" tabindex="0" aria-label="Playhead position" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(app.frac * 100)} onkeydown={(e) => { if (e.key === 'ArrowLeft') { e.preventDefault(); app.rewind(); } else if (e.key === 'ArrowRight') { e.preventDefault(); app.forward(); } }} title="Click or drag to move the playhead" style="height:34px; flex:none; border-bottom:1px solid #2a2a2e; position:relative; background:#131315; margin-left:168px; cursor:col-resize;">
      {#each ticks as tk, i (i)}
        <div style="position:absolute; top:0; bottom:0; left:{tk.left}; border-left:1px solid #232328; padding:9px 0 0 6px; pointer-events:none;"><span class="mono" style="font-size:10px; color:#5e5e66;">{tk.label}</span></div>
      {/each}
    </div>

    <!-- marker lane -->
    <div style="height:26px; flex:none; position:relative; background:#141416; border-bottom:1px solid #2a2a2e; margin-left:168px;">
      {#each app.markers as f, i (f)}
        {@const vis = (f - app.viewStart) / app.viewSpan}
        {#if vis >= -0.02 && vis <= 1.02}
          <div role="button" tabindex="0" onclick={() => app.seek(f)} onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); app.seek(f); } }} style="position:absolute; top:0; bottom:0; left:{clamp01(vis) * 100}%; transform:translateX(-1px); cursor:pointer; display:flex; align-items:center;">
            <div style="width:2px; height:100%; background:#f5c451; opacity:.5;"></div>
            <div class="mono" style="background:#f5c451; color:#3a2c00; font-size:10px; font-weight:600; padding:2px 5px; border-radius:0 4px 4px 0;">{'M' + (i + 1)}</div>
          </div>
        {/if}
      {/each}
    </div>

    <!-- tracks -->
    <div style="flex:1; overflow-y:auto; position:relative;">
      {#each Array(n) as _, i (i)}
        {@const base = 'Ch ' + (i + 1)}
        {@const muted = !!app.muted[i]}
        {@const soloed = !!app.soloed[i]}
        <div role="button" tabindex="-1" onclick={() => selectAndReveal(i)} onkeydown={(e) => { if (e.key === 'Enter') selectAndReveal(i); }} style="display:flex; height:46px; border-bottom:1px solid #1e1e22; background:{i % 2 === 0 ? '#18181b' : '#151517'}; box-shadow:inset 3px 0 0 {app.selTrack === i ? '#3fbf6f' : 'transparent'}; transition:box-shadow .8s ease;">
          <div style="width:168px; flex:none; border-right:1px solid #2a2a2e; display:flex; align-items:center; gap:8px; padding:0 10px;">
            <span class="mono" style="font-size:10px; color:#52525a; width:18px; flex:none;">{pad(i + 1)}</span>
            {#if app.editingTrack === i}
              <input use:focusSelect bind:value={app.trackNameVal} onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); app.commitTrackRename(); } else if (e.key === 'Escape') { e.preventDefault(); app.cancelTrackRename(); } }} onblur={() => app.commitTrackRename()} style="flex:1; min-width:0; box-sizing:border-box; background:#111113; border:1px solid #3fbf6f; border-radius:5px; padding:3px 6px; font:500 12px 'IBM Plex Sans'; color:#e6e6e8; outline:none;" />
            {:else}
              <span ondblclick={() => app.startTrackRename(i, app.trackName(i, base))} role="textbox" tabindex="-1" title="Double-click to rename" style="font-size:12px; font-weight:500; color:#cfcfd4; flex:1; min-width:0; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; cursor:text;">{app.trackName(i, base)}</span>
            {/if}
            <button onclick={() => app.toggleMute(i)} style="cursor:pointer; width:20px; height:20px; border-radius:4px; border:none; font:700 10px 'IBM Plex Mono'; flex:none; background:{muted ? '#e2473b' : '#26262b'}; color:{muted ? '#fff' : '#6a6a72'};">M</button>
            <button onclick={() => app.toggleSolo(i)} style="cursor:pointer; width:20px; height:20px; border-radius:4px; border:none; font:700 10px 'IBM Plex Mono'; flex:none; background:{soloed ? '#f5c451' : '#26262b'}; color:{soloed ? '#3a2c00' : '#6a6a72'};">S</button>
            <div style="position:relative; width:4px; height:30px; border-radius:2px; flex:none; overflow:hidden; background:{muted ? '#3a3a40' : 'linear-gradient(to top,#3fbf6f 0%,#3fbf6f 72%,#f5c451 78%,#f5c451 88%,#e2473b 94%,#e2473b 100%)'};"><div style="position:absolute; left:0; right:0; top:0; height:calc(100% - {meterPct(i)}); background:#1c1c20; transition:height {app.playing ? '0s' : '.28s ease-out'};"></div></div>
          </div>
          <div style="flex:1; position:relative; min-width:0;">
            <canvas data-wave="1" data-row={i} style="position:absolute; inset:6px 0; width:100%; height:34px; display:block; opacity:{muted ? 0.18 : (app.anySolo && !soloed ? 0.3 : 1)};"></canvas>
            {#if app.computing && app.peakMax.length === 0}
              <div style="position:absolute; inset:6px 0; border-radius:3px; overflow:hidden; background:#16181a;">
                <div style="position:absolute; left:0; right:0; top:50%; height:1px; background:#23262a;"></div>
                <div class="shimmer" style="position:absolute; inset:0; background:linear-gradient(90deg, transparent 0%, rgba(63,191,111,.12) 50%, transparent 100%); background-size:220% 100%;"></div>
              </div>
            {/if}
          </div>
        </div>
      {/each}
    </div>

    <!-- decode progress (slow first overview off external media) -->
    {#if app.computing}
      {@const pct = Math.round(app.peaksProgress * 100)}
      <div style="position:absolute; top:60px; left:168px; right:0; z-index:7; pointer-events:none; display:flex; flex-direction:column; align-items:center;">
        <div style="width:100%; height:2px; background:#1c1c20;">
          <div style="height:100%; width:{pct}%; background:#3fbf6f; box-shadow:0 0 8px rgba(63,191,111,.6); transition:width .18s linear;"></div>
        </div>
        <div class="mono" style="margin-top:14px; font-size:11px; color:#7fe0a3; background:rgba(14,14,16,.85); border:1px solid rgba(63,191,111,.32); padding:5px 12px; border-radius:7px; display:flex; align-items:center; gap:8px;">
          <span style="width:7px; height:7px; border-radius:50%; background:#3fbf6f;" class="wf-pulse"></span>
          Decoding waveform · {pct}%
        </div>
      </div>
    {/if}

    <!-- playhead -->
    {#if playheadShow}
      <div style="position:absolute; top:34px; bottom:0; left:{playheadAbs}; width:1px; background:#3fbf6f; pointer-events:none; box-shadow:0 0 6px rgba(63,191,111,.6); z-index:5;"><div style="position:absolute; top:-1px; left:-4px; width:9px; height:9px; background:#3fbf6f; transform:rotate(45deg);"></div></div>
    {/if}

    <!-- selection / loop region -->
    {#if app.selActive}
      <div style="position:absolute; top:60px; bottom:0; left:{selStartAbs}; width:{selWidthAbs}; background:{app.loop ? 'rgba(63,191,111,.13)' : 'rgba(63,191,111,.08)'}; pointer-events:none; z-index:3;"></div>
      <div style="position:absolute; top:34px; bottom:0; left:{selStartAbs}; width:1.5px; background:rgba(63,191,111,.55); pointer-events:none; z-index:4;"></div>
      <div style="position:absolute; top:34px; bottom:0; left:{selEndAbs}; width:1.5px; background:rgba(63,191,111,.55); pointer-events:none; z-index:4;"></div>
      <div role="button" tabindex="-1" aria-label="Move selection" onpointerdown={onSelMove} title="Drag to move selection" style="position:absolute; top:29px; height:5px; left:{selStartAbs}; width:{selWidthAbs}; background:{app.loop ? '#3fbf6f' : 'rgba(63,191,111,.6)'}; cursor:grab; z-index:6;"></div>
      <div style="position:absolute; top:6px; left:{selMidAbs}; transform:translateX(-50%); z-index:7; pointer-events:none;"><span class="mono" style="background:#0e0e10; border:1px solid rgba(63,191,111,.4); color:#7fe0a3; font-size:10px; padding:2px 7px; border-radius:5px; white-space:nowrap;">{selDurStr}</span></div>
    {/if}
    {#if sInV >= 0 && sInV <= 1}
      <!-- fixed hit area (never transforms, so the cursor never loses it) -->
      <div role="slider" tabindex="-1" aria-label="Selection start" aria-valuenow={Math.round(app.selStart * 100)} onpointerdown={onSelStart} onpointerenter={() => onHandleEnter('start')} onpointerleave={() => onHandleLeave('start')} ondblclick={() => resetHandle('start')} title="Selection / loop start — drag · double-click to reset" style="position:absolute; top:13px; left:{selStartAbs}; transform:translateX(-50%); width:12px; height:17px; cursor:ew-resize; z-index:{hz.start ?? (app.selDragging || hov.start ? 8 : 1)};">
        <!-- visual: slides on peek/tuck; ignores the pointer so hit-testing stays put -->
        <div style="position:absolute; inset:0; transform:translateX({hx.start}px); transition:transform .16s ease; border-radius:0 0 4px 4px; background:#3fbf6f; display:flex; align-items:flex-end; justify-content:center; padding-bottom:3px; box-shadow:0 2px 6px rgba(0,0,0,.45); pointer-events:none;"><span style="width:2px; height:8px; background:#0e2a1a; border-radius:1px;"></span></div>
      </div>
    {/if}
    {#if sOutV >= 0 && sOutV <= 1}
      <div role="slider" tabindex="-1" aria-label="Selection end" aria-valuenow={Math.round(app.selEnd * 100)} onpointerdown={onSelEnd} onpointerenter={() => onHandleEnter('end')} onpointerleave={() => onHandleLeave('end')} ondblclick={() => resetHandle('end')} title="Selection / loop end — drag · double-click to reset" style="position:absolute; top:13px; left:{selEndAbs}; transform:translateX(-50%); width:12px; height:17px; cursor:ew-resize; z-index:{hz.end ?? (app.selDragging || hov.end ? 8 : 1)};">
        <div style="position:absolute; inset:0; transform:translateX({hx.end}px); transition:transform .16s ease; border-radius:0 0 4px 4px; background:#3fbf6f; display:flex; align-items:flex-end; justify-content:center; padding-bottom:3px; box-shadow:0 2px 6px rgba(0,0,0,.45); pointer-events:none;"><span style="width:2px; height:8px; background:#0e2a1a; border-radius:1px;"></span></div>
      </div>
    {/if}
  </div>

  <!-- navigator / zoom -->
  <div style="flex:none; height:28px; border-top:1px solid #2a2a2e; background:#131315; display:flex; align-items:center;">
    <div style="width:168px; flex:none; border-right:1px solid #2a2a2e; display:flex; align-items:center; gap:5px; padding:0 8px; height:100%;">
      <button onclick={() => app.zoomOut()} title="Zoom out" aria-label="Zoom out" style="cursor:pointer; width:22px; height:20px; border-radius:5px; border:1px solid #2a2a2e; background:#222226; color:#cfcfd4; display:flex; align-items:center; justify-content:center;"><svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M5 12h14" /></svg></button>
      <button onclick={() => app.zoomIn()} title="Zoom in" aria-label="Zoom in" style="cursor:pointer; width:22px; height:20px; border-radius:5px; border:1px solid #2a2a2e; background:#222226; color:#cfcfd4; display:flex; align-items:center; justify-content:center;"><svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M12 5v14M5 12h14" /></svg></button>
      <span class="mono" style="font-size:9.5px; color:#7a7a82; flex:1; text-align:center;">{app.zoomLabel}</span>
      <button onclick={() => app.zoomFit()} title="Fit whole session" style="cursor:pointer; padding:0 7px; height:20px; border-radius:5px; border:1px solid #2a2a2e; background:#222226; color:#9a9aa2; font:600 9.5px 'IBM Plex Sans';">Fit</button>
    </div>
    <div bind:this={ovEl} role="slider" tabindex="-1" aria-label="Timeline overview" aria-valuenow={Math.round(app.viewStart * 100)} onpointerdown={onNavJump} style="flex:1; position:relative; height:14px; margin:0 10px; background:#0e0e10; border:1px solid #232328; border-radius:7px; cursor:pointer; overflow:hidden;">
      {#if app.selActive}
        <div style="position:absolute; top:0; bottom:0; left:{app.selStart * 100}%; width:{(app.selEnd - app.selStart) * 100}%; background:{app.loop ? 'rgba(63,191,111,.34)' : 'rgba(63,191,111,.18)'}; border-left:1px solid rgba(63,191,111,.65); border-right:1px solid rgba(63,191,111,.65); box-sizing:border-box; pointer-events:none;"></div>
      {/if}
      {#each app.markers as f (f)}
        <div style="position:absolute; top:2px; bottom:2px; width:1px; background:rgba(245,196,81,.5); left:{f * 100}%;"></div>
      {/each}
      <div style="position:absolute; top:0; bottom:0; width:1px; background:#3fbf6f; left:{app.frac * 100}%;"></div>
      <div role="button" tabindex="-1" aria-label="Pan view" onpointerdown={onNavPan} style="position:absolute; top:0; bottom:0; left:{app.viewStart * 100}%; width:{app.viewSpan * 100}%; min-width:10px; background:rgba(63,191,111,.16); border:1px solid rgba(63,191,111,.55); border-radius:6px; cursor:grab; box-sizing:border-box;">
        <div role="button" tabindex="-1" aria-label="Zoom from left" onpointerdown={onNavLeft} style="position:absolute; left:-3px; top:0; bottom:0; width:8px; cursor:ew-resize;"></div>
        <div role="button" tabindex="-1" aria-label="Zoom from right" onpointerdown={onNavRight} style="position:absolute; right:-3px; top:0; bottom:0; width:8px; cursor:ew-resize;"></div>
      </div>
    </div>
  </div>
</div>

<style>
  .shimmer { animation: wfshimmer 1.15s linear infinite; }
  @keyframes wfshimmer {
    0% { background-position: 120% 0; }
    100% { background-position: -120% 0; }
  }
  .wf-pulse { animation: wfpulse 1.1s ease-in-out infinite; }
  @keyframes wfpulse {
    0%, 100% { opacity: 1; }
    50% { opacity: 0.3; }
  }
</style>

<script lang="ts">
  import { app } from '$lib/state.svelte';
  import { pad, levelToMeterPct } from '$lib/format';

  const stripColors = ['#3fbf6f', '#4e9ad6', '#e0a44c', '#b78bd0', '#d77a6b'];

  const n = $derived(app.channelCount);
  const channels = $derived(Array.from({ length: n }, (_, i) => i));

  function activeOf(i: number): boolean {
    return app.anySolo ? !!app.soloed[i] : !app.muted[i];
  }
  function linGain(i: number): number {
    return app.throwToLinear(app.gainThrow(i));
  }
  // Post-fader channel meter: live engine level while playing; rests at 0 when
  // stopped/paused (a meter shows output, not a preview — avoids a pause jump).
  function meterPct(i: number): string {
    if (!activeOf(i) || !app.playing || !app.levels.length) return '0%';
    return levelToMeterPct(Math.min(1, (app.levels[i] ?? 0) * linGain(i)));
  }
  function panLabel(p: number): string {
    return Math.abs(p) < 0.02 ? 'C' : p < 0 ? 'L' + Math.round(-p * 100) : 'R' + Math.round(p * 100);
  }

  // Master meter: the engine's real L/R output while playing; rests at 0 otherwise.
  const master = $derived.by(() =>
    app.playing && app.levels.length
      ? { l: levelToMeterPct(app.masterLevel.l), r: levelToMeterPct(app.masterLevel.r) }
      : { l: '0%', r: '0%' },
  );

  // ---- pointer drag helpers ----
  function drag(onMove: (e: PointerEvent) => void): void {
    const move = (e: PointerEvent) => onMove(e);
    const up = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
  }
  /** Fader: map pointer-Y within the throw to 0..1 (1 = top). */
  function faderDown(e: PointerEvent, set: (t: number) => void): void {
    e.preventDefault();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const apply = (y: number) => set(Math.min(1, Math.max(0, 1 - (y - r.top) / r.height)));
    apply(e.clientY);
    drag((ev) => apply(ev.clientY));
  }
  /** Pan knob: relative drag, up = right, down = left. */
  function panDown(e: PointerEvent, i: number): void {
    e.preventDefault();
    const startY = e.clientY;
    const startPan = app.panOf(i);
    drag((ev) => app.setPan(i, startPan + (startY - ev.clientY) / 120));
  }
  function resizeDown(e: PointerEvent): void {
    e.preventDefault();
    const startY = e.clientY;
    const startH = app.drawerH;
    drag((ev) => app.setDrawerH(startH + (startY - ev.clientY)));
  }
</script>

<!-- shared fader cap (console-style, with grip ridges + green indicator) -->
{#snippet faderCap()}
  <svg viewBox="0 0 26 52" width="26" height="52" style="display:block; filter:drop-shadow(0 2px 4px rgba(0,0,0,.6));">
    <defs>
      <linearGradient id="fcap" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stop-color="#54545d" /><stop offset=".12" stop-color="#3a3a42" /><stop offset=".34" stop-color="#222227" /><stop offset=".48" stop-color="#141417" /><stop offset=".5" stop-color="#18181c" /><stop offset=".54" stop-color="#26262c" /><stop offset=".72" stop-color="#3a3a42" /><stop offset=".9" stop-color="#4a4a53" /><stop offset="1" stop-color="#55555e" />
      </linearGradient>
    </defs>
    <rect x="1" y="1" width="24" height="50" rx="3.5" fill="url(#fcap)" stroke="#121216" stroke-width="1" />
    <g stroke-linecap="round">
      <line x1="5" y1="8" x2="21" y2="8" stroke="rgba(0,0,0,.5)" stroke-width="1.4" /><line x1="5" y1="13" x2="21" y2="13" stroke="rgba(0,0,0,.5)" stroke-width="1.4" /><line x1="5" y1="18" x2="21" y2="18" stroke="rgba(0,0,0,.55)" stroke-width="1.4" /><line x1="5" y1="34" x2="21" y2="34" stroke="rgba(0,0,0,.4)" stroke-width="1.4" /><line x1="5" y1="39" x2="21" y2="39" stroke="rgba(0,0,0,.38)" stroke-width="1.4" /><line x1="5" y1="44" x2="21" y2="44" stroke="rgba(0,0,0,.34)" stroke-width="1.4" /><line x1="5" y1="8.9" x2="21" y2="8.9" stroke="rgba(255,255,255,.08)" stroke-width=".7" /><line x1="5" y1="34.9" x2="21" y2="34.9" stroke="rgba(255,255,255,.1)" stroke-width=".7" />
    </g>
    <rect x="2" y="2" width="22" height="1.4" rx=".7" fill="rgba(255,255,255,.22)" />
    <rect x="0.6" y="24.4" width="24.8" height="3" rx="1.2" fill="#3fbf6f" />
    <rect x="0.6" y="24.4" width="24.8" height="1.1" rx=".5" fill="rgba(180,255,212,.7)" />
  </svg>
{/snippet}

<!-- shared per-fader dB scale (taper ticks: +10 / 0 / −10 / −20 / −40 / −∞) -->
{#snippet dbScale()}
  <div style="position:absolute; left:2px; top:0; bottom:0; width:17px; pointer-events:none; z-index:1;">
    <div style="position:absolute; right:0; bottom:calc(100% - 3px); transform:translateY(50%); display:flex; align-items:center; justify-content:flex-end; gap:1.5px; width:100%;"><span class="mono" style="font-size:6.5px; color:#5a5a62;">+10</span><span style="width:3px; height:1px; background:#46464c;"></span></div>
    <div style="position:absolute; right:0; bottom:87.5%; transform:translateY(50%);"><span style="display:block; width:3px; height:1px; background:#34343a;"></span></div>
    <div style="position:absolute; right:0; bottom:75%; transform:translateY(50%); display:flex; align-items:center; justify-content:flex-end; gap:1.5px; width:100%;"><span class="mono" style="font-size:6.5px; color:#a6a6ae; font-weight:700;">0</span><span style="width:4px; height:1px; background:#6a6a72;"></span></div>
    <div style="position:absolute; right:0; bottom:68.75%; transform:translateY(50%);"><span style="display:block; width:3px; height:1px; background:#34343a;"></span></div>
    <div style="position:absolute; right:0; bottom:62.5%; transform:translateY(50%); display:flex; align-items:center; justify-content:flex-end; gap:1.5px; width:100%;"><span class="mono" style="font-size:6.5px; color:#5a5a62;">-10</span><span style="width:3px; height:1px; background:#46464c;"></span></div>
    <div style="position:absolute; right:0; bottom:50%; transform:translateY(50%); display:flex; align-items:center; justify-content:flex-end; gap:1.5px; width:100%;"><span class="mono" style="font-size:6.5px; color:#5a5a62;">-20</span><span style="width:3px; height:1px; background:#46464c;"></span></div>
    <div style="position:absolute; right:0; bottom:40%; transform:translateY(50%);"><span style="display:block; width:3px; height:1px; background:#34343a;"></span></div>
    <div style="position:absolute; right:0; bottom:30%; transform:translateY(50%); display:flex; align-items:center; justify-content:flex-end; gap:1.5px; width:100%;"><span class="mono" style="font-size:6.5px; color:#5a5a62;">-40</span><span style="width:3px; height:1px; background:#46464c;"></span></div>
    <div style="position:absolute; right:0; bottom:15%; transform:translateY(50%);"><span style="display:block; width:3px; height:1px; background:#34343a;"></span></div>
    <div style="position:absolute; right:0; bottom:3px; transform:translateY(50%); display:flex; align-items:center; justify-content:flex-end; gap:1.5px; width:100%;"><span class="mono" style="font-size:6.5px; color:#5a5a62;">-∞</span><span style="width:3px; height:1px; background:#46464c;"></span></div>
  </div>
{/snippet}

{#if app.mixerOpen}
  <div style="flex:none; height:{app.drawerH}px; border-top:1px solid #2a2a2e; background:#161618; display:flex; flex-direction:column; min-height:0;">
    <div onpointerdown={resizeDown} role="separator" aria-label="Resize mixer" title="Drag to resize" style="flex:none; height:8px; cursor:ns-resize; display:flex; align-items:center; justify-content:center;">
      <div style="width:42px; height:3px; border-radius:2px; background:#34343a;"></div>
    </div>
    <div style="flex:none; height:32px; border-bottom:1px solid #1e1e22; display:flex; align-items:center; justify-content:space-between; padding:0 14px;">
      <div style="display:flex; align-items:center; gap:9px;">
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="#3fbf6f" stroke-width="2" stroke-linecap="round"><path d="M5 21v-7M5 10V3M12 21v-9M12 8V3M19 21v-5M19 12V3M2 14h6M9 8h6M16 16h6" /></svg>
        <div style="font-size:12px; font-weight:600;">Mixer</div>
        <div class="mono" style="font-size:10.5px; color:#7a7a82;">{n} ch</div>
      </div>
      <button class="hide-btn" onclick={() => app.toggleMixer()} title="Hide mixer" aria-label="Hide mixer" style="cursor:pointer; width:26px; height:26px; border-radius:6px; border:none; background:transparent; color:#7a7a82; display:flex; align-items:center; justify-content:center;">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 13l6 6 6-6" /><path d="M6 5l6 6 6-6" /></svg>
      </button>
    </div>
    <div style="flex:1; min-height:0; display:flex; overflow-x:auto; overflow-y:hidden; background:#161618;">
      {#each channels as i (i)}
        {@const muted = !!app.muted[i]}
        {@const soloed = !!app.soloed[i]}
        {@const t = app.gainThrow(i)}
        {@const pan = app.panOf(i)}
        {@const pct = Math.round(t * 100) + '%'}
        {@const sel = app.selTrack === i}
        <div data-strip={i} style="width:64px; flex:none; border-right:1px solid #1e1e22; display:flex; flex-direction:column; align-items:center; padding:0 0 10px; background:{soloed ? 'rgba(245,196,81,.05)' : muted ? '#141416' : '#19191c'}; box-shadow:{sel ? 'inset 0 0 0 1.5px rgba(63,191,111,.6)' : 'none'}; transition:box-shadow .45s ease;">
          <div style="width:100%; height:3px; background:{stripColors[i % stripColors.length]};"></div>
          <div class="mono" style="font-size:9px; color:#52525a; margin-top:7px;">{pad(i + 1)}</div>
          <!-- pan knob -->
          <div onpointerdown={(e) => panDown(e, i)} ondblclick={() => app.setPan(i, 0)} role="slider" aria-label="Pan" aria-valuenow={Math.round(pan * 100)} tabindex="-1" title="Pan — drag · double-click to center" style="margin-top:8px; width:28px; height:28px; border-radius:50%; background:linear-gradient(145deg,#2e2e35,#161619); border:1px solid #0f0f12; box-shadow:inset 0 1px 1.5px rgba(255,255,255,.13), inset 0 -2px 4px rgba(0,0,0,.55), 0 1px 2px rgba(0,0,0,.5); position:relative; cursor:ns-resize;">
            <div style="position:absolute; left:50%; top:3px; width:2.5px; height:10px; background:#3fbf6f; border-radius:2px; box-shadow:0 0 4px rgba(63,191,111,.55); transform-origin:50% 11px; transform:translateX(-50%) rotate({Math.round(pan * 135)}deg);"></div>
            <div style="position:absolute; left:50%; top:50%; width:7px; height:7px; border-radius:50%; background:radial-gradient(circle at 50% 35%,#26262c,#101013); box-shadow:inset 0 1px 1px rgba(0,0,0,.6); transform:translate(-50%,-50%);"></div>
          </div>
          <div class="mono" style="font-size:8.5px; color:#6a6a72; margin-top:4px;">{panLabel(pan)}</div>
          <!-- fader area: dB scale · console fader · meter -->
          <div style="margin-top:35px; flex:1; min-height:30px; position:relative; display:flex; justify-content:center; width:100%;">
            {@render dbScale()}
            <div onpointerdown={(e) => faderDown(e, (v) => app.setGain(i, v))} ondblclick={() => app.setGain(i, 0.75)} role="slider" aria-label="Level" aria-valuenow={Math.round(t * 100)} tabindex="-1" title="Level — drag (double-click: unity)" style="position:relative; width:48px; cursor:ns-resize; display:flex; justify-content:center;">
              <div style="position:absolute; top:0; bottom:0; width:7px; border-radius:3px; background:#0c0c0e; box-shadow:inset 0 0 0 1px #2a2a2e, inset 0 1px 3px rgba(0,0,0,.7);"></div>
              <div style="position:absolute; bottom:0; width:4px; border-radius:3px; height:clamp(3px, {pct}, calc(100% - 3px)); background:{muted ? '#4a4a52' : '#3fbf6f'};"></div>
              <div style="position:absolute; bottom:clamp(3px, {pct}, calc(100% - 3px)); transform:translateY(50%); width:26px; display:flex; justify-content:center; pointer-events:none;">{@render faderCap()}</div>
            </div>
            <div style="position:absolute; right:6px; top:0; bottom:0; width:4px; border-radius:2px; overflow:hidden; pointer-events:none; background:linear-gradient(to top,#3fbf6f 0%,#3fbf6f 72%,#f5c451 78%,#f5c451 88%,#e2473b 94%,#e2473b 100%);"><div style="position:absolute; left:0; right:0; top:0; height:calc(100% - {meterPct(i)}); background:#161618; transition:height {app.playing ? '0s' : '.28s ease-out'};"></div></div>
          </div>
          <div class="mono" style="font-size:8.5px; color:#8c8c93; margin-top:35px;">{app.dbLabel(t)}</div>
          <div style="display:flex; gap:3px; margin-top:6px;">
            <button onclick={() => app.toggleMute(i)} title="Mute" style="cursor:pointer; width:16px; height:16px; border-radius:3px; border:none; font:700 8px 'IBM Plex Mono'; background:{muted ? '#e2473b' : '#26262b'}; color:{muted ? '#fff' : '#6a6a72'};">M</button>
            <button onclick={() => app.toggleSolo(i)} title="Solo" style="cursor:pointer; width:16px; height:16px; border-radius:3px; border:none; font:700 8px 'IBM Plex Mono'; background:{soloed ? '#f5c451' : '#26262b'}; color:{soloed ? '#3a2c00' : '#6a6a72'};">S</button>
          </div>
          <div style="font-size:9.5px; color:#cfcfd4; margin-top:7px; width:100%; text-align:center; padding:0 4px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis;">{app.trackName(i, 'Ch ' + (i + 1))}</div>
        </div>
      {/each}
      <!-- master strip -->
      <div style="width:80px; flex:none; border-left:1px solid #2a2a2e; background:#1d1d20; display:flex; flex-direction:column; align-items:center; padding:0 0 10px;">
        <div style="width:100%; height:3px; background:#9a9aa2;"></div>
        <div style="font-size:9px; font-weight:700; letter-spacing:.1em; color:#9a9aa2; margin-top:7px;">MAIN</div>
        <div style="height:36px;"></div>
        <div style="flex:1; min-height:30px; position:relative; display:flex; justify-content:center; width:100%;">
          {@render dbScale()}
          <div onpointerdown={(e) => faderDown(e, (v) => app.setMaster(v))} ondblclick={() => app.setMaster(0.75)} role="slider" aria-label="Master level" aria-valuenow={Math.round(app.masterGain * 100)} tabindex="-1" title="Master level — drag (double-click: unity)" style="position:relative; width:48px; cursor:ns-resize; display:flex; justify-content:center;">
            <div style="position:absolute; top:0; bottom:0; width:7px; border-radius:3px; background:#0c0c0e; box-shadow:inset 0 0 0 1px #2a2a2e, inset 0 1px 3px rgba(0,0,0,.7);"></div>
            <div style="position:absolute; bottom:0; width:4px; border-radius:3px; height:clamp(3px, {Math.round(app.masterGain * 100) + '%'}, calc(100% - 3px)); background:#3fbf6f;"></div>
            <div style="position:absolute; bottom:clamp(3px, {Math.round(app.masterGain * 100) + '%'}, calc(100% - 3px)); transform:translateY(50%); width:26px; display:flex; justify-content:center; pointer-events:none;">{@render faderCap()}</div>
          </div>
          <div style="position:absolute; right:11px; top:0; bottom:0; display:flex; gap:3px;">
            <div style="position:relative; width:4px; flex:none; border-radius:2px; overflow:hidden; background:linear-gradient(to top,#3fbf6f 0%,#3fbf6f 72%,#f5c451 78%,#f5c451 88%,#e2473b 94%,#e2473b 100%);"><div style="position:absolute; left:0; right:0; top:0; height:calc(100% - {master.l}); background:#1d1d20; transition:height {app.playing ? '0s' : '.28s ease-out'};"></div></div>
            <div style="position:relative; width:4px; flex:none; border-radius:2px; overflow:hidden; background:linear-gradient(to top,#3fbf6f 0%,#3fbf6f 72%,#f5c451 78%,#f5c451 88%,#e2473b 94%,#e2473b 100%);"><div style="position:absolute; left:0; right:0; top:0; height:calc(100% - {master.r}); background:#1d1d20; transition:height {app.playing ? '0s' : '.28s ease-out'};"></div></div>
          </div>
        </div>
        <div class="mono" style="font-size:8.5px; color:#8c8c93; margin-top:26px;">{app.dbLabel(app.masterGain)}</div>
        <div style="font-size:9.5px; color:#cfcfd4; margin-top:7px;">Main L/R</div>
      </div>
    </div>
  </div>
{:else}
  <div class="closed-bar" onclick={() => app.toggleMixer()} role="button" tabindex="0" onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); app.toggleMixer(); } }} title="Show mixer" style="flex:none; height:30px; border-top:1px solid #2a2a2e; background:#1a1a1d; display:flex; align-items:center; gap:10px; padding:0 14px; cursor:pointer;">
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="#3fbf6f" stroke-width="2" stroke-linecap="round"><path d="M5 21v-7M5 10V3M12 21v-9M12 8V3M19 21v-5M19 12V3M2 14h6M9 8h6M16 16h6" /></svg>
    <div style="font-size:12px; font-weight:600; color:#cfcfd4;">Mixer</div>
    <div class="mono" style="font-size:10.5px; color:#7a7a82;">{n} ch</div>
    <div style="flex:1;"></div>
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="#7a7a82" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 13l6-6 6 6" /><path d="M6 19l6-6 6 6" /></svg>
  </div>
{/if}

<style>
  .hide-btn:hover { background: #2c2c32; color: #cfcfd4; }
  .closed-bar:hover { background: #1e1e22; }
</style>

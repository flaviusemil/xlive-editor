<script lang="ts">
  import { app } from '$lib/state.svelte';
  import { fmtF } from '$lib/format';

  const tcMain = $derived(fmtF(app.frac * app.duration));
</script>

<div style="flex:none; border-bottom:1px solid #2a2a2e; padding:10px 18px; display:grid; grid-template-columns:1fr auto 1fr; align-items:center; gap:14px;">
  <!-- LEFT: transport keys -->
  <div style="justify-self:start; display:flex; align-items:center; gap:3px; background:#141416; border:1px solid #2a2a2e; border-radius:12px; padding:4px;">
    <button class="tkey" onclick={() => app.rewind()} title="Back 5 s" aria-label="Back 5 seconds">
      <svg width="15" height="15" viewBox="0 0 24 24" fill="currentColor"><path d="M6 5h2v14H6z M18 5l-9 7 9 7z" /></svg>
    </button>
    <button class="tplay" onclick={() => app.togglePlay()} title="Play / pause" aria-label="Play or pause">
      {#if app.playing}
        <svg width="17" height="17" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="5" width="4" height="14" rx="1" /><rect x="14" y="5" width="4" height="14" rx="1" /></svg>
      {:else}
        <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor"><path d="M9 5l9 7-9 7z" /></svg>
      {/if}
    </button>
    <button class="tkey" onclick={() => app.stop()} title="Stop" aria-label="Stop">
      <svg width="13" height="13" viewBox="0 0 24 24" fill="currentColor"><rect x="5" y="5" width="14" height="14" rx="2" /></svg>
    </button>
    <button class="tkey" onclick={() => app.forward()} title="Forward 5 s" aria-label="Forward 5 seconds">
      <svg width="15" height="15" viewBox="0 0 24 24" fill="currentColor"><path d="M18 5h-2v14h2z M6 5l9 7-9 7z" /></svg>
    </button>
    <div style="width:1px; height:20px; background:#2a2a2e; margin:0 3px;"></div>
    <button
      onclick={() => app.toggleLoop()}
      title="Loop"
      aria-label="Loop"
      style="cursor:pointer; width:40px; height:38px; border-radius:8px; border:none; display:flex; align-items:center; justify-content:center; background:{app.loop ? 'rgba(63,191,111,.18)' : 'transparent'}; color:{app.loop ? '#7fe0a3' : '#9a9aa2'};"
    >
      <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 2l4 4-4 4" /><path d="M3 11V9a4 4 0 0 1 4-4h14" /><path d="M7 22l-4-4 4-4" /><path d="M21 13v2a4 4 0 0 1-4 4H3" /></svg>
    </button>
  </div>

  <!-- CENTER: timecode -->
  <div class="mono" style="justify-self:center; padding:9px 18px; background:#0e0e10; border:1px solid #2a2a2e; border-radius:9px; font-size:24px; font-weight:600; color:#3fbf6f; letter-spacing:.04em; line-height:1; box-shadow:inset 0 1px 0 rgba(255,255,255,.04);">{tcMain}</div>

  <!-- RIGHT: output -->
  <div style="justify-self:end; display:flex; align-items:center; gap:9px;">
    <button class="export-btn" onclick={() => app.openExport()} title="Export WAV per track" aria-label="Export">
      <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="#3fbf6f" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v12" /><path d="M7 10l5 5 5-5" /><path d="M5 20h14" /></svg>
      Export
    </button>
  </div>
</div>

<!-- The playback engine could not start for this session (no output device, a
     format it cannot open): Play does nothing then, so say why. -->
{#if app.audioError}
  <div role="alert" style="flex:none; border-bottom:1px solid #2a2a2e; padding:8px 18px;">
    <div style="background:rgba(226,71,59,.1); border:1px solid rgba(226,71,59,.4); border-radius:8px; padding:9px 11px; font-size:12px; color:#f3a59d;">Playback is unavailable: {app.audioError}</div>
  </div>
{/if}

<style>
  .tkey {
    width: 40px;
    height: 38px;
    border-radius: 8px;
    border: none;
    background: transparent;
    color: #9a9aa2;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background 0.12s, color 0.12s;
  }
  .tkey:hover {
    background: #222226;
    color: #e6e6e8;
  }
  .tplay {
    width: 48px;
    height: 38px;
    border-radius: 8px;
    border: none;
    background: #3fbf6f;
    color: #0e2a1a;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }
  .export-btn {
    display: flex;
    align-items: center;
    gap: 9px;
    background: #26262b;
    color: #e6e6e8;
    border: 1px solid #2f2f35;
    padding: 9px 15px 9px 13px;
    border-radius: 9px;
    font: 600 13px 'IBM Plex Sans';
    cursor: pointer;
    transition: background 0.12s, border-color 0.12s;
  }
  .export-btn:hover {
    background: #2c2c32;
    border-color: #3fbf6f;
  }
</style>

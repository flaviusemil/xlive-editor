<script lang="ts">
  import { app } from '$lib/state.svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { version as pkgVersion } from '../../../package.json';

  const appWindow = getCurrentWindow();
  const connected = $derived(app.sessions.length > 0);
  let maximized = $state(false);

  // Track maximize state for the maximize/restore glyph (Windows/Linux).
  $effect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    const refresh = () =>
      appWindow.isMaximized().then((m) => { if (active) maximized = m; }).catch(() => {});
    refresh();
    appWindow
      .onResized(refresh)
      .then((u) => { if (active) unlisten = u; else u(); })
      .catch(() => {});
    return () => { active = false; unlisten?.(); };
  });
</script>

{#snippet brand(showSub: boolean)}
  <div style="display:flex; align-items:center; gap:9px; pointer-events:none;">
    <div style="width:20px; height:20px; border-radius:5px; background:rgba(63,191,111,.14); border:1px solid rgba(63,191,111,.3); display:flex; align-items:center; justify-content:center; color:#3fbf6f; flex:none;">
      <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M4 10v4M9 6v12M14 3v18M19 8v8"/></svg>
    </div>
    <span style="font-size:12px; font-weight:600; color:#cfcfd4;">XLIVE Editor</span>
  </div>
{/snippet}

{#snippet statusPill(pulse: boolean)}
  {#if connected}
    <div class="mono" style="display:flex; align-items:center; gap:8px; background:rgba(63,191,111,.1); border:1px solid rgba(63,191,111,.32); border-radius:999px; padding:5px 12px 5px 10px; pointer-events:none; flex:none;">
      <span style="position:relative; width:7px; height:7px; display:inline-flex;">
        <span style="position:absolute; inset:0; border-radius:50%; background:#3fbf6f;"></span>
        {#if pulse}<span class="pulse" style="position:absolute; inset:-3px; border-radius:50%; background:rgba(63,191,111,.5);"></span>{/if}
      </span>
      <span style="font-size:10px; font-weight:600; letter-spacing:.14em; color:#3fbf6f; white-space:nowrap;">CARD LOADED</span>
    </div>
  {:else}
    <div class="mono" style="display:flex; align-items:center; gap:8px; background:rgba(120,120,130,.06); border:1px solid #2a2a2e; border-radius:999px; padding:5px 12px 5px 10px; pointer-events:none; flex:none;">
      <span style="width:7px; height:7px; border-radius:50%; background:#5e5e66;"></span>
      <span style="font-size:10px; font-weight:600; letter-spacing:.14em; color:#7a7a82; white-space:nowrap;">NO CARD</span>
    </div>
  {/if}
{/snippet}

<!-- Home/launcher shows the app version (plain mono); the editor shows the
     CARD LOADED status pill — matching the design's title-bar variants. -->
{#snippet titleStatus(pulse: boolean)}
  {#if app.view === 'launcher'}
    <span class="mono" style="font-size:10.5px; color:#5e5e66; white-space:nowrap; pointer-events:none;">v{pkgVersion}</span>
  {:else}
    {@render statusPill(pulse)}
  {/if}
{/snippet}

{#if app.os === 'macos'}
  <!-- macOS: native traffic lights via Overlay title-bar style; we reserve ~78px
       on the left so content clears them, dim centered title, status pill right. -->
  <div data-tauri-drag-region style="height:42px; flex:none; background:#1c1c1f; border-bottom:1px solid #2a2a2e; display:flex; align-items:center; padding:0 16px 0 78px; gap:14px;">
    <div style="flex:1; text-align:center; font-size:12.5px; color:#8c8c93; letter-spacing:.04em; pointer-events:none;">XLIVE&nbsp;Editor</div>
    {@render titleStatus(true)}
  </div>
{:else if app.os === 'linux'}
  <!-- Linux (GNOME CSD): brand left, dim centered title, pill, rounded controls. -->
  <div data-tauri-drag-region style="height:42px; flex:none; background:#1c1c1f; border-bottom:1px solid #2a2a2e; display:flex; align-items:center; padding:0 10px 0 14px; gap:14px;">
    {@render brand(false)}
    <div style="flex:1; text-align:center; font-size:11.5px; color:#6a6a72; pointer-events:none;">XLIVE Editor</div>
    {@render titleStatus(true)}
    <div style="display:flex; align-items:center; gap:7px;">
      <button class="lin-btn" aria-label="Minimize" onclick={() => appWindow.minimize()}>
        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M5 12h14" /></svg>
      </button>
      <button class="lin-btn" aria-label={maximized ? 'Restore' : 'Maximize'} onclick={() => appWindow.toggleMaximize()}>
        <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><rect x="5" y="5" width="14" height="14" rx="1" /></svg>
      </button>
      <button class="lin-btn lin-close" aria-label="Close" onclick={() => appWindow.close()}>
        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M6 6l12 12M18 6L6 18" /></svg>
      </button>
    </div>
  </div>
{:else}
  <!-- Windows 11 (default): brand left, status pill, square controls flush right. -->
  <div data-tauri-drag-region style="height:42px; flex:none; background:#1c1c1f; border-bottom:1px solid #2a2a2e; display:flex; align-items:center; padding:0 0 0 14px; gap:14px;">
    {@render brand(true)}
    <div style="flex:1; pointer-events:none;"></div>
    <div style="margin-right:8px; pointer-events:none;">{@render titleStatus(true)}</div>
    <div style="display:flex; align-items:stretch; height:100%;">
      <button class="win-btn" aria-label="Minimize" title="Minimize" onclick={() => appWindow.minimize()}>
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6"><path d="M5 12h14" /></svg>
      </button>
      <button class="win-btn" aria-label={maximized ? 'Restore' : 'Maximize'} title={maximized ? 'Restore' : 'Maximize'} onclick={() => appWindow.toggleMaximize()}>
        {#if maximized}
          <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6"><rect x="6" y="8" width="10" height="10" /><path d="M9 8 V5 H19 V15 H16" /></svg>
        {:else}
          <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6"><rect x="5" y="5" width="14" height="14" /></svg>
        {/if}
      </button>
      <button class="win-btn win-close" aria-label="Close" title="Close" onclick={() => appWindow.close()}>
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M6 6l12 12M18 6L6 18" /></svg>
      </button>
    </div>
  </div>
{/if}

<style>
  /* Windows caption controls: 46px square, full height, flush. */
  .win-btn {
    width: 46px;
    height: 100%;
    border: none;
    background: transparent;
    color: #b8b8be;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background 0.12s, color 0.12s;
  }
  .win-btn:hover { background: #2a2a2e; }
  .win-close:hover { background: #e2473b; color: #fff; }

  /* Linux (GNOME CSD): rounded 26px control buttons. */
  .lin-btn {
    width: 26px;
    height: 26px;
    border-radius: 50%;
    border: none;
    background: #26262b;
    color: #cfcfd4;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background 0.12s, color 0.12s;
  }
  .lin-btn:hover { background: #303036; }
  .lin-close:hover { background: #e2473b; color: #fff; }

  /* Status-pulse ring (all platforms). */
  .pulse { animation: cardpulse 2.2s ease-out infinite; }
  @keyframes cardpulse {
    0% { transform: scale(1); opacity: 0.7; }
    70% { transform: scale(2.6); opacity: 0; }
    100% { opacity: 0; }
  }
</style>

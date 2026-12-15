<script lang="ts">
  import { app } from '$lib/state.svelte';
  import { fmtH } from '$lib/format';

  const open = $derived(app.markersOpen);
</script>

<!--
  Single width-animated shell (236px ↔ 40px). The full panel is pinned at its
  natural 236px width and clipped by the shell as it narrows, so the content
  slides out under the collapsed "Markers" tab instead of snapping away.
-->
<div
  class="mk-shell"
  style="flex:none; width:{open ? '236px' : '40px'}; border-left:1px solid #2a2a2e; background:#1a1a1d; position:relative; overflow:hidden; min-height:0; z-index:2;"
>
  <!-- expanded panel -->
  <div
    class="mk-full"
    style="position:absolute; top:0; bottom:0; left:0; width:236px; display:flex; flex-direction:column;
           opacity:{open ? 1 : 0}; transform:translateX({open ? '0' : '28px'});
           transition:opacity .18s ease, transform .28s cubic-bezier(.4,0,.2,1);
           pointer-events:{open ? 'auto' : 'none'};"
    aria-hidden={!open}
  >
    <div style="padding:11px 8px 9px 14px; display:flex; align-items:center; justify-content:space-between; border-bottom:1px solid #2a2a2e;">
      <div style="display:flex; align-items:center; gap:8px;">
        <div style="font-size:13px; font-weight:600;">Markers</div>
        <div class="mono" style="font-size:11px; color:#7a7a82;">{app.markers.length}</div>
      </div>
      <button class="icon-btn" onclick={() => app.toggleMarkers()} title="Hide markers" aria-label="Hide markers" tabindex={open ? 0 : -1} style="cursor:pointer; width:26px; height:26px; border-radius:6px; border:none; background:transparent; color:#7a7a82; display:flex; align-items:center; justify-content:center;">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M13 6l6 6-6 6" /><path d="M6 6l6 6-6 6" /></svg>
      </button>
    </div>
    <div style="padding:8px 8px 2px;">
      <button class="add-marker" onclick={() => app.addMarker()} tabindex={open ? 0 : -1}>
        <svg width="13" height="14" viewBox="0 0 24 24" fill="currentColor"><path d="M5 2h13l-3.5 5L18 12H7v10H5z" /></svg>
        Add marker <span class="mono" style="opacity:.7;">{app.nextMarkerLabel}</span>
      </button>
    </div>
    <div style="flex:1; overflow-y:auto; padding:6px;">
      {#each app.markers as f, i (f)}
        {@const cur = Math.abs(f - app.frac) < 0.006}
        <div
          class="marker-row"
          role="button"
          tabindex={open ? 0 : -1}
          onclick={() => app.seek(f)}
          onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); app.seek(f); } }}
          style="cursor:pointer; display:flex; align-items:center; gap:10px; padding:9px 10px; border-radius:7px; background:{cur ? 'rgba(245,196,81,.14)' : '#1e1e22'}; border:1px solid {cur ? '#f5c451' : 'transparent'}; margin-bottom:4px;"
        >
          <span class="mono" style="font-size:12px; font-weight:600; color:{cur ? '#f5c451' : '#cfcfd4'}; width:30px; flex:none;">{'M' + (i + 1)}</span>
          <span class="mono" style="font-size:12px; color:#b8b8be; flex:1;">{fmtH(f * app.duration)}</span>
          <button class="del" onclick={(e) => { e.stopPropagation(); app.deleteMarker(f); }} title="Delete marker" aria-label="Delete marker" tabindex={open ? 0 : -1} style="cursor:pointer; border:none; background:transparent; color:#5e5e66; width:18px; height:18px; border-radius:4px; font-size:14px; line-height:1;">×</button>
        </div>
      {/each}
    </div>
    <div style="padding:10px 12px; border-top:1px solid #2a2a2e; font-size:10.5px; color:#52525a; line-height:1.5;">Tap a marker to jump · × to delete.</div>
  </div>

  <!-- collapsed tab (fades in as the panel slides away under it) -->
  <div
    class="mk-strip"
    style="position:absolute; top:0; bottom:0; right:0; width:40px; display:flex; flex-direction:column; align-items:center; padding:10px 0; gap:12px; background:#1a1a1d;
           opacity:{open ? 0 : 1}; transition:opacity .18s ease {open ? '0s' : '.08s'};
           pointer-events:{open ? 'none' : 'auto'};"
    aria-hidden={open}
  >
    <button class="icon-btn" onclick={() => app.toggleMarkers()} title="Show markers" aria-label="Show markers" tabindex={open ? -1 : 0} style="cursor:pointer; width:26px; height:26px; border-radius:6px; border:none; background:transparent; color:#7a7a82; display:flex; align-items:center; justify-content:center;">
      <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 6l-6 6 6 6" /><path d="M18 6l-6 6 6 6" /></svg>
    </button>
    <button onclick={() => app.addMarker()} title="Add marker at playhead" aria-label="Add marker" tabindex={open ? -1 : 0} style="cursor:pointer; width:26px; height:26px; border-radius:6px; border:none; background:rgba(245,196,81,.12); color:#f5c451; display:flex; align-items:center; justify-content:center; font-size:16px; line-height:1;">+</button>
    <div style="writing-mode:vertical-rl; font-size:10px; letter-spacing:.14em; text-transform:uppercase; color:#7a7a82;">Markers</div>
    <div class="mono" style="font-size:11px; color:#3fbf6f;">{app.markers.length}</div>
  </div>
</div>

<style>
  .mk-shell {
    transition: width 0.28s cubic-bezier(0.4, 0, 0.2, 1);
  }
  .icon-btn:hover { background: #2c2c32; color: #cfcfd4; }
  .add-marker {
    width: 100%;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    background: rgba(245, 196, 81, 0.12);
    border: 1px solid rgba(245, 196, 81, 0.32);
    color: #f5c451;
    border-radius: 8px;
    padding: 9px;
    font: 600 12px 'IBM Plex Sans';
    transition: background 0.12s;
  }
  .add-marker:hover { background: rgba(245, 196, 81, 0.18); }
  .del:hover { color: #e2473b; }
</style>

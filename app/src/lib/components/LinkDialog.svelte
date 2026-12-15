<script lang="ts">
  import { app } from '$lib/state.svelte';
</script>

{#if app.showLink}
  <div class="overlay" role="button" tabindex="-1" aria-label="Close link dialog" onclick={() => app.closeLink()} onkeydown={(e) => { if (e.key === 'Escape') { e.preventDefault(); app.closeLink(); } }} style="position:absolute; inset:0; z-index:55; background:rgba(8,8,10,.64); display:flex; align-items:center; justify-content:center;">
    <div role="presentation" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()} style="width:480px; max-height:88%; overflow:auto; background:#1a1a1d; border:1px solid #2a2a2e; border-radius:13px; box-shadow:0 28px 80px rgba(0,0,0,.55);">
      <div style="padding:18px 20px; border-bottom:1px solid #2a2a2e; display:flex; align-items:flex-start; justify-content:space-between; gap:12px;">
        <div style="min-width:0;">
          <div style="font-size:16px; font-weight:600;">Link another card</div>
          <div style="font-size:11.5px; color:#7a7a82; margin-top:5px;">Attach the matching half of this recording — the Wing writes channels 1–32 and 33–64 to separate cards. Pick the drive that holds the other half.</div>
        </div>
        <button onclick={() => app.closeLink()} title="Close" aria-label="Close" style="flex:none; cursor:pointer; width:28px; height:28px; border-radius:7px; border:1px solid #2a2a2e; background:#222226; color:#8c8c93; font-size:16px; line-height:1;">×</button>
      </div>

      <div style="padding:16px 20px; display:flex; flex-direction:column; gap:9px;">
        <div style="font-size:11px; letter-spacing:.06em; text-transform:uppercase; color:#7a7a82;">Detected drives</div>
        {#each app.linkCandidates as d (d.path)}
          <div class="cand" role="button" tabindex="0" onclick={() => app.linkTo(d)} onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); app.linkTo(d); } }} style="cursor:pointer; display:flex; align-items:center; gap:12px; padding:11px 12px; border-radius:9px; border:1px solid #2a2a2e; background:#161618;">
            <div style="width:34px; height:34px; flex:none; border-radius:8px; background:rgba(63,191,111,.12); border:1px solid rgba(63,191,111,.28); display:flex; align-items:center; justify-content:center; color:#3fbf6f;"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="4" width="16" height="16" rx="2" /><path d="M9 4v6h6" /></svg></div>
            <div style="flex:1; min-width:0;">
              <div style="display:flex; align-items:center; gap:8px;"><span style="font-size:13px; font-weight:600; color:#e6e6e8;">{d.slot}</span><span class="mono" style="font-size:11px; color:#8c8c93;">{d.label}</span></div>
              <div class="mono" style="font-size:10.5px; color:#6a6a72; margin-top:2px;">{d.has_match ? 'Matching session found' : 'X_LIVE folder'}</div>
            </div>
            {#if d.has_match}<span style="flex:none; font:600 9.5px 'IBM Plex Mono'; color:#7fd4a0; background:rgba(63,191,111,.14); border:1px solid rgba(63,191,111,.34); border-radius:5px; padding:3px 7px;">MATCH</span>{/if}
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#5e5e66" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="flex:none;"><path d="M9 18l6-6-6-6" /></svg>
          </div>
        {/each}
        {#if app.linkCandidates.length === 0}
          <div style="font-size:12px; color:#6a6a72; padding:6px 2px;">No other volumes with an X_LIVE folder are mounted.</div>
        {/if}
        <div class="browse" role="button" tabindex="0" onclick={() => app.browseLink()} onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); app.browseLink(); } }} style="cursor:pointer; margin-top:3px; display:flex; align-items:center; justify-content:center; gap:8px; border:1.5px dashed #34343a; border-radius:10px; padding:13px; background:#161618; color:#9a9aa2; font:600 12px 'IBM Plex Sans';">
          <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 3h8a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" /></svg>
          Browse for an X_LIVE folder…
        </div>
      </div>

      <div style="padding:14px 20px; border-top:1px solid #2a2a2e; display:flex; justify-content:flex-end;">
        <button onclick={() => app.closeLink()} style="cursor:pointer; padding:10px 16px; border-radius:9px; border:1px solid #34343a; background:#222226; color:#e6e6e8; font:600 13px 'IBM Plex Sans';">Cancel</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .mono { font-family: 'IBM Plex Mono', monospace; }
  .cand:hover { border-color: #3fbf6f; background: #1b1f1c; }
  .browse:hover { border-color: #3fbf6f; color: #cfcfd4; }
</style>

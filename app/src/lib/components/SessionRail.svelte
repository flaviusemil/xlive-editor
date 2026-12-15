<script lang="ts">
  import { app } from '$lib/state.svelte';
  import { fmtH, rateLabel, fmtBytes, pad } from '$lib/format';

  let query = $state('');
</script>

{#if app.railOpen}
  <div style="width:300px; flex:none; background:#1a1a1d; border-right:1px solid #2a2a2e; display:flex; flex-direction:column; min-height:0;">
    <div style="display:flex; align-items:center; border-bottom:1px solid #2a2a2e;">
      <button
        class="back-region"
        onclick={() => app.backToLauncher()}
        title="Back to projects"
        style="cursor:pointer; flex:1; min-width:0; padding:11px 8px 11px 16px; display:flex; align-items:center; gap:10px; border:none; background:transparent; text-align:left;"
      >
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="#8c8c93" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 18l-6-6 6-6"/></svg>
        <div style="flex:1; min-width:0;">
          <div style="font-size:9px; letter-spacing:.12em; text-transform:uppercase; color:#7a7a82;">Project</div>
          <div style="font-size:12.5px; font-weight:600; color:#cfcfd4; margin-top:1px;">{app.currentProject}</div>
        </div>
      </button>
      <button
        class="icon-btn"
        onclick={() => app.toggleRail()}
        title="Hide sessions"
        style="flex:none; margin-right:8px; cursor:pointer; width:26px; height:26px; border-radius:6px; border:none; background:transparent; color:#7a7a82; display:flex; align-items:center; justify-content:center;"
      >
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 6l-6 6 6 6"/><path d="M18 6l-6 6 6 6"/></svg>
      </button>
    </div>
    {#if app.sel}
      <div style="padding:10px 14px; border-bottom:1px solid #232327;">
        {#if !app.linkB}
          <button class="link-btn" onclick={() => app.openLink()} title="Pair the matching recording on the other SD card (order doesn't matter)" style="width:100%; cursor:pointer; display:flex; align-items:center; justify-content:center; gap:7px; background:transparent; border:1px dashed #3a3a40; color:#9a9aa2; border-radius:8px; padding:9px 10px; font:600 11px 'IBM Plex Sans';">
            <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 17H7A5 5 0 0 1 7 7h2" /><path d="M15 7h2a5 5 0 0 1 0 10h-2" /><line x1="8" y1="12" x2="16" y2="12" /></svg>
            Link another card · {app.linkRangeLabel}
          </button>
        {:else}
          <div style="display:flex; align-items:center; gap:9px; background:rgba(63,191,111,.09); border:1px solid rgba(63,191,111,.3); border-radius:8px; padding:8px 10px;">
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="#3fbf6f" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 17H7A5 5 0 0 1 7 7h2" /><path d="M15 7h2a5 5 0 0 1 0 10h-2" /><line x1="8" y1="12" x2="16" y2="12" /></svg>
            <div style="flex:1; min-width:0;">
              <div style="font-size:11px; font-weight:600; color:#eafff2;">Cards linked · {app.channelCount} ch</div>
              <div class="mono" style="font-size:10px; color:#7fd4a0; white-space:nowrap; overflow:hidden; text-overflow:ellipsis;">+ {app.linkB.label}</div>
            </div>
            <button class="detach-btn" onclick={() => app.detachLink()} title="Detach card" aria-label="Detach card" style="flex:none; cursor:pointer; width:22px; height:22px; border-radius:6px; border:none; background:transparent; color:#7fd4a0; display:flex; align-items:center; justify-content:center;">
              <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M18 6L6 18M6 6l12 12" /></svg>
            </button>
          </div>
        {/if}
      </div>
    {/if}
    <div style="padding:16px 16px 10px; display:flex; align-items:center; justify-content:space-between;">
      <div style="font-size:14px; font-weight:600; letter-spacing:.02em;">Sessions</div>
      <button class="new-btn" onclick={() => app.openNew()} style="border:none; cursor:pointer; background:#26262b; color:#cfcfd4; font:600 11px 'IBM Plex Sans'; padding:6px 10px; border-radius:6px; display:flex; align-items:center; gap:5px;"><span style="font-size:14px; line-height:1; color:#3fbf6f;">+</span> New</button>
    </div>
    <div style="padding:0 16px 10px;">
      <div style="display:flex; align-items:center; gap:8px; background:#111113; border:1px solid #2a2a2e; border-radius:7px; padding:7px 10px;">
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="#5e5e66" stroke-width="2.4"><circle cx="11" cy="11" r="7"/><line x1="21" y1="21" x2="16.5" y2="16.5"/></svg>
        <input
          class="search-input"
          type="text"
          placeholder="Search sessions…"
          bind:value={query}
          style="flex:1; background:transparent; border:none; outline:none; color:#e6e6e8; font-size:12px;"
        />
      </div>
    </div>
    <div style="flex:1; overflow-y:auto; padding:4px 10px 14px;">
      {#each app.sorted as s, i (s.folder_name)}
        {@const idx = pad(app.sorted.length - i)}
        {@const selected = s.folder_name === app.selId}
        {#if app.titleOf(s).toLowerCase().includes(query.toLowerCase()) || s.folder_name.toLowerCase().includes(query.toLowerCase())}
          <div
            class="session-row"
            class:is-selected={selected}
            role="button"
            tabindex="0"
            onclick={() => app.select(s.folder_name)}
            oncontextmenu={(e) => { e.preventDefault(); app.openCtx(s.folder_name, e.clientX, e.clientY); }}
            onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); app.select(s.folder_name); } }}
            style="cursor:pointer; padding:11px 12px; border-radius:8px; margin-bottom:6px; border:1px solid {selected ? '#3fbf6f' : 'transparent'}; background:{selected ? 'rgba(63,191,111,.12)' : 'transparent'}; display:flex; gap:11px;"
          >
            <div class="mono" style="font-size:10.5px; color:#52525a; padding-top:2px; width:16px; flex:none; text-align:right;">{idx}</div>
            <div style="flex:1; min-width:0;">
              <!-- line 1: title alone (full width) -->
              <div style="font-size:13px; font-weight:600; color:{selected ? '#eafff2' : '#cfcfd4'}; white-space:nowrap; overflow:hidden; text-overflow:ellipsis;">{app.titleOf(s)}</div>
              <!-- line 2: hex + datetime (left) · drive (right) -->
              <div style="display:flex; align-items:baseline; justify-content:space-between; gap:8px; margin-top:4px;">
                <div class="mono" style="font-size:10px; color:#6a6a72; display:flex; gap:8px; min-width:0; white-space:nowrap;">
                  <span style="color:#52525a; flex:none;">{s.folder_name}</span>
                  {#if app.hasName(s)}<span style="overflow:hidden; text-overflow:ellipsis;">{s.started}</span>{/if}
                </div>
                <div class="mono" style="font-size:10.5px; color:#5e5e66; flex:none;">{s.card}</div>
              </div>
              <!-- line 3: meta -->
              <div style="display:flex; align-items:center; gap:10px; margin-top:6px; font-size:11px; color:#7a7a82;">
                <span class="mono">{fmtH(s.duration_secs)}</span>
                <span style="width:3px;height:3px;border-radius:50%;background:#3a3a40;"></span>
                <span>{s.channels} tr</span>
                <span style="width:3px;height:3px;border-radius:50%;background:#3a3a40;"></span>
                <span>{rateLabel(s.sample_rate)}</span>
              </div>
            </div>
            <button
              class="icon-btn"
              onclick={(e) => { e.stopPropagation(); app.openRename(s.folder_name); }}
              title="Rename session"
              style="flex:none; align-self:flex-start; cursor:pointer; width:24px; height:24px; border-radius:6px; border:none; background:transparent; color:#5e5e66; display:flex; align-items:center; justify-content:center;"
            >
              <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/></svg>
            </button>
          </div>
        {/if}
      {/each}
    </div>
    <div style="border-top:1px solid #2a2a2e; padding:12px 16px; display:flex; align-items:center; gap:10px;">
      <div style="flex:1;">
        <div style="font-size:11px; color:#7a7a82;">{app.currentProject}</div>
        <div style="height:5px; background:#26262b; border-radius:3px; margin-top:5px; overflow:hidden;"><div style="width:{app.openCardInfo?.used_pct ?? '0%'}; height:100%; background:#3fbf6f;"></div></div>
      </div>
      <div class="mono" style="font-size:10.5px; color:#5e5e66;">{app.openCardInfo ? app.openCardInfo.free + ' free' : fmtBytes(app.sessions.reduce((a, s) => a + s.total_bytes, 0)) + ' rec'}</div>
    </div>
  </div>
{:else}
  <div style="width:40px; flex:none; background:#1a1a1d; border-right:1px solid #2a2a2e; display:flex; flex-direction:column; align-items:center; padding:10px 0; gap:12px;">
    <button
      class="icon-btn"
      onclick={() => app.toggleRail()}
      title="Show sessions"
      style="cursor:pointer; width:26px; height:26px; border-radius:6px; border:none; background:transparent; color:#7a7a82; display:flex; align-items:center; justify-content:center;"
    >
      <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M13 6l6 6-6 6"/><path d="M6 6l6 6-6 6"/></svg>
    </button>
    <div style="writing-mode:vertical-rl; font-size:10px; letter-spacing:.14em; text-transform:uppercase; color:#7a7a82;">Sessions</div>
  </div>
{/if}

<style>
  .mono { font-family: 'IBM Plex Mono', monospace; }

  .back-region:hover { background: #1e1e22; }

  .icon-btn:hover { background: #2c2c32; color: #cfcfd4; }

  .session-row:hover:not(.is-selected) { background: #1e1e22; }

  .search-input::placeholder { color: #5e5e66; }

  .link-btn:hover { border-color: rgba(63, 191, 111, .6); color: #eafff2; }
  .detach-btn:hover { background: rgba(63, 191, 111, .18); color: #eafff2; }
</style>
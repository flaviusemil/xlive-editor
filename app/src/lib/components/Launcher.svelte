<script lang="ts">
  import { app } from '$lib/state.svelte';

  function fmtWhen(ts: number): string {
    const d = new Date(ts);
    const now = new Date();
    const pad = (n: number) => n.toString().padStart(2, '0');
    const hm = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
    if (d.toDateString() === now.toDateString()) return `Today ${hm}`;
    const y = new Date(now);
    y.setDate(now.getDate() - 1);
    if (d.toDateString() === y.toDateString()) return `Yesterday ${hm}`;
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  }
</script>

<!-- media-type glyph for the kind badge -->
{#snippet kindIcon(kind: string)}
  {#if kind === 'Removable'}
    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linejoin="round" stroke-linecap="round"><path d="M6 18h12M12 5l6 9H6z" /></svg>
  {:else if kind === 'SSD'}
    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><rect x="3.5" y="6" width="17" height="12" rx="2" /><path d="M7 10.5h3M7 13.5h7" /></svg>
  {:else if kind === 'HDD'}
    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><circle cx="12" cy="12" r="7.5" /><circle cx="12" cy="12" r="1.6" fill="currentColor" stroke="none" /><path d="M16.6 7.4l1.6-1.6" /></svg>
  {:else}
    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"><rect x="3" y="5" width="18" height="14" rx="2" /></svg>
  {/if}
{/snippet}

<div style="flex:1; min-height:0; display:flex; flex-direction:column; position:relative;">
  <div style="position:absolute; top:-170px; left:50%; transform:translateX(-50%); width:780px; height:380px; background:radial-gradient(ellipse at center, rgba(63,191,111,.10), transparent 70%); pointer-events:none;"></div>

  <div style="flex:1; min-height:0; overflow-y:auto; display:flex; align-items:center; justify-content:center; padding:40px; position:relative; z-index:1;">
    <div style="width:100%; max-width:940px;">
      <div style="display:flex; align-items:center; gap:16px; margin-bottom:30px;">
        <div style="width:54px; height:54px; flex:none; border-radius:14px; background:linear-gradient(145deg,#222226,#161618); border:1px solid #2a2a2e; display:flex; align-items:center; justify-content:center; box-shadow:0 8px 24px rgba(0,0,0,.4); color:#3fbf6f;">
          <svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 10v4M8 6v12M12 3v18M16 7v10M20 9v6" /></svg>
        </div>
        <div>
          <div style="font-size:11px; letter-spacing:.16em; text-transform:uppercase; color:#3fbf6f; font-weight:600;">XLIVE EDITOR</div>
          <div style="font-size:27px; font-weight:600; margin-top:4px; letter-spacing:-.01em;">Open a recording</div>
        </div>
      </div>

      <div style="display:grid; grid-template-columns:1.15fr 1fr; gap:22px; align-items:start;">
        <!-- Detected cards -->
        <div>
          <div style="display:flex; align-items:center; justify-content:space-between; margin-bottom:11px;">
            <div style="font-size:11px; letter-spacing:.08em; text-transform:uppercase; color:#7a7a82; font-weight:600;">Detected media</div>
            <div class="mono" style="font-size:10.5px; color:#52525a;">{app.cards.length} mounted</div>
          </div>
          <div style="display:flex; flex-direction:column; gap:10px;">
            {#each app.cards as c (c.path)}
              <button class="card-tile" onclick={() => app.openCard(c.path, c.slot, c)}>
                <div style="width:44px; height:44px; flex:none; border-radius:10px; background:rgba(63,191,111,.12); border:1px solid rgba(63,191,111,.28); display:flex; align-items:center; justify-content:center; color:#3fbf6f;">
                  <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M7 3h7l4 4v13a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V5a2 2 0 0 1 2-2z" /><path d="M10 3v3M13 3v3" /></svg>
                </div>
                <div style="flex:1; min-width:0;">
                  <div style="display:flex; align-items:center; gap:8px; flex-wrap:wrap;">
                    <span style="font-size:15px; font-weight:600;">{c.slot}</span>
                    {#if c.label && c.label !== c.slot}
                      <span class="mono" style="font-size:12.5px; font-weight:600; color:#aeaeb6;">{c.label}</span>
                    {/if}
                    <span class="kind-chip">{@render kindIcon(c.kind)}<span>{c.kind}</span></span>
                  </div>
                  <div style="font-size:11.5px; color:#8c8c93; margin-top:3px; display:flex; gap:8px; align-items:center;">
                    <span>{c.sessions} sessions</span>
                    <span style="width:3px;height:3px;border-radius:50%;background:#3a3a40;"></span>
                    <span>{c.recorded} recorded</span>
                  </div>
                  <div style="height:4px; background:#26262b; border-radius:2px; margin-top:9px; overflow:hidden;"><div style="height:100%; width:{c.used_pct}; background:#3fbf6f;"></div></div>
                </div>
                <div style="text-align:right; flex:none;">
                  <div class="mono" style="font-size:11px; color:#cfcfd4;">{c.free}</div>
                  <div style="font-size:10px; color:#5e5e66; margin-top:2px;">free</div>
                </div>
                <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#5e5e66" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="flex:none;"><path d="M9 6l6 6-6 6" /></svg>
              </button>
            {/each}
            {#if app.cards.length === 0}
              <div style="font-size:12px; color:#6a6a72; padding:14px 4px;">No cards detected — browse for an X_LIVE folder below.</div>
            {/if}
          </div>
          <button class="dropzone" onclick={() => app.browse()}>
            <div style="display:flex; align-items:center; justify-content:center; gap:9px; font-size:13px; font-weight:500;">
              <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" /></svg>
              Browse for an X_LIVE folder…
            </div>
            <div style="font-size:11px; color:#6a6a72; margin-top:5px;">or drop a card folder here</div>
          </button>
        </div>

        <!-- Recent -->
        <div>
          <div style="font-size:11px; letter-spacing:.08em; text-transform:uppercase; color:#7a7a82; font-weight:600; margin-bottom:11px;">Recent</div>
          <div style="display:flex; flex-direction:column; gap:4px;">
            {#each app.recents as r (r.path)}
              <button class="recent-row" onclick={() => app.openCard(r.path)}>
                <div style="width:32px; height:32px; flex:none; border-radius:8px; background:#222226; border:1px solid #2a2a2e; display:flex; align-items:center; justify-content:center; color:#7a7a82;"><svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M5 9v6M9 6v12M13 8v8M17 4v16M21 10v4" /></svg></div>
                <div style="flex:1; min-width:0;">
                  <div style="font-size:13px; font-weight:500; white-space:nowrap; overflow:hidden; text-overflow:ellipsis;">{r.name}</div>
                  <div class="mono" style="font-size:10px; color:#6a6a72; margin-top:2px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis;">{r.sub}</div>
                </div>
                <div style="font-size:10.5px; color:#5e5e66; flex:none; white-space:nowrap;">{fmtWhen(r.when)}</div>
              </button>
            {/each}
            {#if app.recents.length === 0}
              <div style="font-size:12px; color:#5e5e66; padding:8px 4px;">Nothing opened yet.</div>
            {/if}
          </div>
        </div>
      </div>
    </div>
  </div>

  <div style="flex:none; border-top:1px solid #2a2a2e; padding:11px 18px; display:flex; align-items:center; justify-content:space-between; font-size:11px; color:#5e5e66; position:relative; z-index:1;">
    <div style="display:flex; align-items:center; gap:8px;"><span style="width:6px;height:6px;border-radius:50%;background:#3fbf6f;"></span> Ready — {app.cards.length} volume{app.cards.length === 1 ? '' : 's'} mounted</div>
    <div class="mono">Behringer Wing / X32 · X_LIVE multitrack</div>
  </div>
</div>

<style>
  .card-tile {
    cursor: pointer;
    background: #1c1c1f;
    border: 1px solid #2a2a2e;
    border-radius: 12px;
    padding: 15px 16px;
    display: flex;
    gap: 14px;
    align-items: center;
    text-align: left;
    color: inherit;
    font: inherit;
    width: 100%;
    transition: border-color 0.12s, background 0.12s;
  }
  .card-tile:hover {
    border-color: #3fbf6f;
    background: #1b1f1c;
  }
  .dropzone {
    margin-top: 12px;
    border: 1.5px dashed #34343a;
    border-radius: 12px;
    padding: 16px;
    text-align: center;
    cursor: pointer;
    color: #cfcfd4;
    background: transparent;
    font: inherit;
    width: 100%;
    transition: border-color 0.12s, background 0.12s;
  }
  .dropzone:hover {
    border-color: #4a4a52;
    background: #18181b;
  }
  .recent-row {
    cursor: pointer;
    padding: 11px 12px;
    border-radius: 9px;
    display: flex;
    align-items: center;
    gap: 11px;
    border: 1px solid transparent;
    background: transparent;
    color: inherit;
    font: inherit;
    text-align: left;
    width: 100%;
    transition: background 0.12s, border-color 0.12s;
  }
  .recent-row:hover {
    background: #1c1c1f;
    border-color: #2a2a2e;
  }
  .kind-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex: none;
    white-space: nowrap;
    font: 600 9.5px/1 'IBM Plex Mono', monospace;
    letter-spacing: 0.03em;
    text-transform: uppercase;
    color: #9a9aa2;
    background: rgba(255, 255, 255, 0.045);
    border: 1px solid #3a3a40;
    border-radius: 5px;
    padding: 3px 6px;
    align-self: center;
  }
  .kind-chip :global(svg) {
    opacity: 0.85;
  }
</style>

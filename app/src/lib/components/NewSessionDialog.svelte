<script lang="ts">
  import { app } from '$lib/state.svelte';

  const slots = [
    { k: 'SD-A', label: 'SD-A' },
    { k: 'SD-B', label: 'SD-B' },
  ] as const;
  const rates = [
    { k: '48 kHz', label: '48 kHz' },
    { k: '44.1 kHz', label: '44.1 kHz' },
  ] as const;
</script>

{#if app.showNew}
  <div class="overlay" role="button" tabindex="-1" aria-label="Close new session dialog" onclick={() => app.closeNew()} onkeydown={(e) => { if (e.key === 'Escape') { e.preventDefault(); app.closeNew(); } }} style="position:absolute; inset:0; z-index:55; background:rgba(8,8,10,.64); display:flex; align-items:center; justify-content:center;">
    <div role="presentation" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()} style="width:520px; max-height:88%; overflow:auto; background:#1a1a1d; border:1px solid #2a2a2e; border-radius:13px; box-shadow:0 28px 80px rgba(0,0,0,.55);">
      <!-- header -->
      <div style="padding:18px 20px; border-bottom:1px solid #2a2a2e; display:flex; align-items:flex-start; justify-content:space-between; gap:12px;">
        <div style="min-width:0;">
          <div style="font-size:16px; font-weight:600;">New playback session</div>
          <div style="font-size:11.5px; color:#7a7a82; margin-top:5px;">Assemble multi-channel WAVs into a session the console loads from the X_LIVE folder.</div>
        </div>
        <button onclick={() => app.closeNew()} title="Close" aria-label="Close" style="flex:none; cursor:pointer; width:28px; height:28px; border-radius:7px; border:1px solid #2a2a2e; background:#222226; color:#8c8c93; font-size:16px; line-height:1;">×</button>
      </div>

      <div style="padding:18px 20px; display:flex; flex-direction:column; gap:18px;">
        <!-- name -->
        <div>
          <div class="label">Session name <span style="text-transform:none; letter-spacing:0; color:#52525a;">(optional, app-local)</span></div>
          <input type="text" bind:value={app.nw.name} placeholder="e.g. Sunday Service" style="width:100%; box-sizing:border-box; background:#111113; border:1px solid #2a2a2e; border-radius:8px; padding:10px 12px; font:400 13px 'IBM Plex Sans'; color:#e6e6e8; outline:none;" />
        </div>
        <!-- source files (drop zone — wiring is the test-run step) -->
        <div>
          <div class="label">Source files</div>
          <div style="border:1.5px dashed #34343a; border-radius:10px; padding:22px; text-align:center; background:#161618;">
            <svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="#5e5e66" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" style="margin-bottom:8px;"><path d="M12 16V4" /><path d="M7 9l5-5 5 5" /><path d="M5 20h14" /></svg>
            <div style="font-size:13px; color:#cfcfd4;">Drop <span class="mono" style="color:#9a9aa2;">ch_1 … ch_n</span> WAV files</div>
            <div style="font-size:11px; color:#6a6a72; margin-top:4px;">or click to browse · files must share sample rate &amp; length</div>
          </div>
        </div>
        <!-- slot + rate -->
        <div style="display:flex; gap:16px;">
          <div style="flex:1;">
            <div class="label">SD slot</div>
            <div style="display:flex; gap:6px;">
              {#each slots as o (o.k)}
                {@const on = app.nw.slot === o.k}
                <button onclick={() => app.setNew({ slot: o.k })} style="cursor:pointer; flex:1; padding:9px 8px; border-radius:8px; font:600 12px 'IBM Plex Sans'; background:{on ? 'rgba(63,191,111,.16)' : '#202024'}; color:{on ? '#eafff2' : '#7a7a82'}; border:1px solid {on ? '#3fbf6f' : '#2a2a2e'};">{o.label}</button>
              {/each}
            </div>
          </div>
          <div style="flex:1;">
            <div class="label">Sample rate</div>
            <div style="display:flex; gap:6px;">
              {#each rates as o (o.k)}
                {@const on = app.nw.rate === o.k}
                <button onclick={() => app.setNew({ rate: o.k })} style="cursor:pointer; flex:1; padding:9px 8px; border-radius:8px; font:600 12px 'IBM Plex Sans'; background:{on ? 'rgba(63,191,111,.16)' : '#202024'}; color:{on ? '#eafff2' : '#7a7a82'}; border:1px solid {on ? '#3fbf6f' : '#2a2a2e'};">{o.label}</button>
              {/each}
            </div>
          </div>
        </div>
        <div class="mono" style="font-size:10.5px; color:#52525a; line-height:1.5;">The folder name (e.g. 5CD7…) is generated from the creation time when the card mounts.</div>
        <!-- honest note: this is the physical test-run step -->
        <div style="display:flex; align-items:flex-start; gap:8px; background:rgba(245,196,81,.07); border:1px solid rgba(245,196,81,.28); border-radius:8px; padding:10px 12px;">
          <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="#f5c451" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="flex:none; margin-top:1px;"><path d="M12 9v4M12 17h.01" /><path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z" /></svg>
          <div style="font-size:11.5px; color:#d6c089; line-height:1.45;">Test run: writes a 3-second tone session (a new folder) into the open card's <span class="mono">X_LIVE</span>. The <span class="mono">SE_LOG.BIN</span> write format isn't confirmed against hardware yet — eject safely and check the Wing detects it.</div>
        </div>
        {#if app.newError}
          <div style="background:rgba(226,71,59,.1); border:1px solid rgba(226,71,59,.4); border-radius:8px; padding:9px 11px; font-size:12px; color:#f3a59d;">{app.newError}</div>
        {/if}
      </div>

      <!-- footer -->
      <div style="padding:16px 20px; border-top:1px solid #2a2a2e; display:flex; align-items:center; gap:12px; justify-content:flex-end;">
        <button onclick={() => app.closeNew()} disabled={app.creating} style="cursor:{app.creating ? 'not-allowed' : 'pointer'}; padding:10px 16px; border-radius:9px; border:1px solid #34343a; background:#222226; color:#e6e6e8; font:600 13px 'IBM Plex Sans'; opacity:{app.creating ? 0.6 : 1};">Cancel</button>
        <button onclick={() => app.createSession()} disabled={app.creating} title="Write a test session to the open card" style="cursor:{app.creating ? 'wait' : 'pointer'}; padding:10px 18px; border-radius:9px; border:none; background:#3fbf6f; color:#0e2a1a; font:600 13px 'IBM Plex Sans'; opacity:{app.creating ? 0.7 : 1};">{app.creating ? 'Creating…' : 'Create session'}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .label {
    font-size: 11px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: #7a7a82;
    margin-bottom: 9px;
  }
</style>

<script lang="ts">
  import { app } from '$lib/state.svelte';
  import { fmt, fmtH, pad } from '$lib/format';

  const s = $derived(app.sel);
  const dur = $derived(app.duration);
  const n = $derived(app.channelCount);
  const channels = $derived(Array.from({ length: n }, (_, i) => i));

  const specs = $derived(
    s ? `${app.channelCount} ch · ${s.sample_rate / 1000} kHz · ${fmtH(dur)}` : '',
  );

  const rangeIsSel = $derived(app.exp.range === 'sel');
  const rangeIsMarkers = $derived(app.exp.range === 'markers');
  const selDur = $derived((app.selEnd - app.selStart) * dur);
  const selRangeStr = $derived(
    `${fmtH(app.selStart * dur)}   →   ${fmtH(app.selEnd * dur)}    ·    ${fmt(selDur)} selected`,
  );
  const mRange = $derived(app.expMarkerRange);
  const markerDur = $derived((mRange.to - mRange.from) * dur);
  const expDur = $derived(rangeIsSel ? selDur : rangeIsMarkers ? markerDur : dur);

  // included = not toggled-off, and (if "unmuted only") not muted in the editor
  const inclCount = $derived(channels.filter((i) => !app.exp.chOff[i]).length);
  const chCount = $derived(
    Math.max(
      1,
      channels.filter((i) => !app.exp.chOff[i] && !(app.exp.unmutedOnly && app.muted[i])).length,
    ),
  );
  const filesN = $derived(
    app.exp.layout === 'multi' ? 1 : app.exp.layout === 'pairs' ? Math.ceil(chCount / 2) : chCount,
  );
  const bytes = $derived((s ? s.sample_rate : 0) * (Number(app.exp.bit) / 8) * chCount * expDur);
  const sizeStr = $derived(
    bytes >= 1e9 ? (bytes / 1e9).toFixed(1) + ' GB' : Math.round(bytes / 1e6) + ' MB',
  );
  const exportSummary = $derived(
    `${filesN} ${filesN === 1 ? 'file' : 'files'}${app.exp.cue ? ' + cue sheet' : ''}` +
      `${rangeIsSel ? ' · selection' : ''} · ~${sizeStr}`,
  );

  const idle = $derived(app.exp.progress == null);
  const done = $derived(app.exp.done);
  const progressPct = $derived(Math.round(app.exp.progress ?? 0) + '%');
  const etaStr = $derived(
    app.etaSecs != null && app.etaSecs > 0 ? ` · ~${fmt(app.etaSecs)} left` : '',
  );
  const progressTxt = $derived(
    done
      ? `Export complete · ${filesN} files written to ${app.exp.dest}`
      : `Exporting… ${Math.round(app.exp.progress ?? 0)}%${etaStr}`,
  );

  const layouts = [
    { k: 'mono', label: 'Mono / track' },
    { k: 'pairs', label: 'Stereo pairs' },
    { k: 'multi', label: 'Multichannel' },
  ] as const;
  const bits = [
    { k: '16', label: '16-bit' },
    { k: '24', label: '24-bit' },
    { k: '32', label: '32-bit' },
  ] as const;
  // 'Between markers' appears only when there are at least two markers to bound.
  const ranges = $derived<{ k: 'whole' | 'sel' | 'markers'; label: string }[]>([
    { k: 'whole', label: 'Whole session' },
    { k: 'sel', label: 'Selection' },
    ...(app.markers.length >= 2 ? [{ k: 'markers' as const, label: 'Between markers' }] : []),
  ]);
</script>

{#if app.showExport && s}
  <div class="overlay" role="button" tabindex="-1" aria-label="Close export dialog" onclick={() => app.closeExport()} onkeydown={(e) => { if (e.key === 'Escape') { e.preventDefault(); app.closeExport(); } }} style="position:absolute; inset:0; z-index:55; background:rgba(8,8,10,.64); display:flex; align-items:center; justify-content:center;">
    <div role="presentation" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()} style="width:560px; max-height:88%; overflow:auto; background:#1a1a1d; border:1px solid #2a2a2e; border-radius:13px; box-shadow:0 28px 80px rgba(0,0,0,.55);">
      <!-- header -->
      <div style="padding:18px 20px; border-bottom:1px solid #2a2a2e; display:flex; align-items:flex-start; justify-content:space-between; gap:12px;">
        <div style="min-width:0;">
          <div style="font-size:16px; font-weight:600;">Export session</div>
          <div class="mono" style="font-size:11px; color:#7a7a82; margin-top:5px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis;">{app.titleOf(s)} · {s.folder_name} · {specs}</div>
        </div>
        <button onclick={() => app.closeExport()} title="Close" aria-label="Close" style="flex:none; cursor:pointer; width:28px; height:28px; border-radius:7px; border:1px solid #2a2a2e; background:#222226; color:#8c8c93; font-size:16px; line-height:1;">×</button>
      </div>

      <div style="padding:18px 20px; display:flex; flex-direction:column; gap:18px;">
        <!-- file layout -->
        <div>
          <div class="label">File layout</div>
          <div style="display:flex; gap:6px;">
            {#each layouts as o (o.k)}
              {@const on = app.exp.layout === o.k}
              <button onclick={() => app.setExp({ layout: o.k })} style="cursor:pointer; flex:1; padding:9px 8px; border-radius:8px; font:600 12px 'IBM Plex Sans'; background:{on ? 'rgba(63,191,111,.16)' : '#202024'}; color:{on ? '#eafff2' : '#7a7a82'}; border:1px solid {on ? '#3fbf6f' : '#2a2a2e'};">{o.label}</button>
            {/each}
          </div>
        </div>
        <!-- bit depth -->
        <div>
          <div class="label">Bit depth</div>
          <div style="display:flex; gap:6px;">
            {#each bits as o (o.k)}
              {@const on = app.exp.bit === o.k}
              <button onclick={() => app.setExp({ bit: o.k })} style="cursor:pointer; flex:1; padding:9px 8px; border-radius:8px; font:600 12px 'IBM Plex Sans'; background:{on ? 'rgba(63,191,111,.16)' : '#202024'}; color:{on ? '#eafff2' : '#7a7a82'}; border:1px solid {on ? '#3fbf6f' : '#2a2a2e'};">{o.label}</button>
            {/each}
          </div>
        </div>
        <!-- range -->
        <div>
          <div class="label">Export range</div>
          <div style="display:flex; gap:6px;">
            {#each ranges as o (o.k)}
              {@const on = app.exp.range === o.k}
              <button onclick={() => app.setExp({ range: o.k })} style="cursor:pointer; flex:1; padding:9px 8px; border-radius:8px; font:600 12px 'IBM Plex Sans'; background:{on ? 'rgba(63,191,111,.16)' : '#202024'}; color:{on ? '#eafff2' : '#7a7a82'}; border:1px solid {on ? '#3fbf6f' : '#2a2a2e'};">{o.label}</button>
            {/each}
          </div>
          {#if rangeIsSel}
            <div style="display:flex; align-items:center; gap:8px; margin-top:9px; background:#111113; border:1px solid rgba(63,191,111,.3); border-radius:8px; padding:8px 11px;">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="#3fbf6f" stroke-width="2" stroke-linecap="round"><path d="M7 4v16M17 4v16" /><path d="M7 12h10" /></svg>
              <span class="mono" style="font-size:11.5px; color:#9fe7bb;">{selRangeStr}</span>
            </div>
          {:else if rangeIsMarkers}
            <div style="display:flex; align-items:center; gap:8px; margin-top:9px; background:#111113; border:1px solid rgba(63,191,111,.3); border-radius:8px; padding:8px 11px;">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="#f5c451" stroke-width="2" stroke-linecap="round"><path d="M6 4v16M18 4v16" /></svg>
              <select aria-label="Start marker" value={app.exp.mFrom} onchange={(e) => app.setExp({ mFrom: +e.currentTarget.value })} class="mksel">
                {#each app.markers as m, i (i)}<option value={i}>M{i + 1} · {fmtH(m * dur)}</option>{/each}
              </select>
              <span class="mono" style="font-size:12px; color:#7a7a82;">→</span>
              <select aria-label="End marker" value={app.exp.mTo} onchange={(e) => app.setExp({ mTo: +e.currentTarget.value })} class="mksel">
                {#each app.markers as m, i (i)}<option value={i}>M{i + 1} · {fmtH(m * dur)}</option>{/each}
              </select>
              <span class="mono" style="font-size:11.5px; color:#9fe7bb; margin-left:auto; white-space:nowrap;">{fmt(markerDur)}</span>
            </div>
          {/if}
        </div>
        <!-- channels -->
        <div>
          <div style="display:flex; align-items:center; justify-content:space-between; margin-bottom:9px;">
            <div class="label" style="margin:0;">Channels <span style="text-transform:none; letter-spacing:0; color:#52525a;">· {inclCount} of {n}</span></div>
            <div style="display:flex; gap:6px;">
              <button onclick={() => app.chAll()} style="cursor:pointer; padding:5px 10px; border-radius:6px; border:1px solid #2a2a2e; background:#222226; color:#cfcfd4; font:600 11px 'IBM Plex Sans';">All</button>
              <button onclick={() => app.chNone()} style="cursor:pointer; padding:5px 10px; border-radius:6px; border:1px solid #2a2a2e; background:#222226; color:#cfcfd4; font:600 11px 'IBM Plex Sans';">None</button>
            </div>
          </div>
          <div style="display:grid; grid-template-columns:repeat(auto-fill,minmax(98px,1fr)); gap:5px; max-height:132px; overflow-y:auto; padding:2px;">
            {#each channels as i (i)}
              {@const on = !app.exp.chOff[i]}
              <button onclick={() => app.toggleCh(i)} style="cursor:pointer; display:flex; align-items:center; gap:6px; padding:6px 8px; border-radius:6px; font:600 11px 'IBM Plex Sans'; background:{on ? 'rgba(63,191,111,.16)' : '#202024'}; color:{on ? '#eafff2' : '#7a7a82'}; border:1px solid {on ? '#3fbf6f' : '#2a2a2e'}; text-align:left; min-width:0;">
                <span class="mono" style="font-size:9px; opacity:.65; flex:none;">{pad(i + 1)}</span>
                <span style="white-space:nowrap; overflow:hidden; text-overflow:ellipsis;">{app.trackName(i, 'Ch ' + (i + 1))}</span>
              </button>
            {/each}
          </div>
        </div>
        <!-- toggles -->
        <div style="display:flex; align-items:center; justify-content:space-between; gap:14px;">
          <div><div style="font-size:13px; color:#e6e6e8;">Name files from channel names</div><div style="font-size:11px; color:#6a6a72; margin-top:2px;">e.g. 01_Kick In.wav instead of ch_1.wav</div></div>
          <button onclick={() => app.setExp({ useNames: !app.exp.useNames })} aria-label="Toggle file naming" style="flex:none; position:relative; width:40px; height:22px; border-radius:11px; border:none; cursor:pointer; background:{app.exp.useNames ? '#3fbf6f' : '#34343a'};"><span style="position:absolute; top:2px; left:{app.exp.useNames ? '20px' : '2px'}; width:18px; height:18px; border-radius:50%; background:#fff; transition:left .15s;"></span></button>
        </div>
        <div style="display:flex; align-items:center; justify-content:space-between; gap:14px;">
          <div><div style="font-size:13px; color:#e6e6e8;">Only un-muted channels</div><div style="font-size:11px; color:#6a6a72; margin-top:2px;">Skip channels muted in the editor</div></div>
          <button onclick={() => app.setExp({ unmutedOnly: !app.exp.unmutedOnly })} aria-label="Toggle unmuted only" style="flex:none; position:relative; width:40px; height:22px; border-radius:11px; border:none; cursor:pointer; background:{app.exp.unmutedOnly ? '#3fbf6f' : '#34343a'};"><span style="position:absolute; top:2px; left:{app.exp.unmutedOnly ? '20px' : '2px'}; width:18px; height:18px; border-radius:50%; background:#fff; transition:left .15s;"></span></button>
        </div>
        <div style="display:flex; align-items:center; justify-content:space-between; gap:14px;">
          <div><div style="font-size:13px; color:#e6e6e8;">Marker cue sheet (.csv)</div><div style="font-size:11px; color:#6a6a72; margin-top:2px;">Exports M1…Mn with timecodes</div></div>
          <button onclick={() => app.setExp({ cue: !app.exp.cue })} aria-label="Toggle cue sheet" style="flex:none; position:relative; width:40px; height:22px; border-radius:11px; border:none; cursor:pointer; background:{app.exp.cue ? '#3fbf6f' : '#34343a'};"><span style="position:absolute; top:2px; left:{app.exp.cue ? '20px' : '2px'}; width:18px; height:18px; border-radius:50%; background:#fff; transition:left .15s;"></span></button>
        </div>
        <!-- destination -->
        <div>
          <div class="label">Destination</div>
          <div style="display:flex; gap:8px;">
            <div class="mono" style="flex:1; min-width:0; background:#111113; border:1px solid #2a2a2e; border-radius:8px; padding:9px 11px; font-size:12px; color:#b8b8be; white-space:nowrap; overflow:hidden; text-overflow:ellipsis;" title={app.exp.dest}>{app.exp.dest}</div>
            <button onclick={() => app.browseDest()} style="flex:none; cursor:pointer; padding:9px 14px; border-radius:8px; border:1px solid #34343a; background:#222226; color:#cfcfd4; font:600 12px 'IBM Plex Sans';">Browse…</button>
          </div>
        </div>
        {#if app.exportError}
          <div style="background:rgba(226,71,59,.1); border:1px solid rgba(226,71,59,.4); border-radius:8px; padding:9px 11px; font-size:12px; color:#f3a59d;">{app.exportError}</div>
        {/if}
      </div>

      <!-- footer -->
      <div style="padding:16px 20px; border-top:1px solid #2a2a2e; display:flex; align-items:center; gap:12px;">
        {#if idle}
          <div style="flex:1; font-size:12px; color:#7a7a82;">{exportSummary}</div>
          <button onclick={() => app.closeExport()} style="cursor:pointer; padding:10px 16px; border-radius:9px; border:1px solid #34343a; background:#222226; color:#e6e6e8; font:600 13px 'IBM Plex Sans';">Cancel</button>
          <button onclick={() => app.runExport()} style="cursor:pointer; padding:10px 18px; border-radius:9px; border:none; background:#3fbf6f; color:#0e2a1a; font:600 13px 'IBM Plex Sans';">Export</button>
        {:else}
          <div style="flex:1; min-width:0;">
            <div style="height:8px; background:#26262b; border-radius:4px; overflow:hidden;"><div style="height:100%; width:{progressPct}; background:#3fbf6f; transition:width .15s;"></div></div>
            <div class="mono" style="font-size:11px; color:#8c8c93; margin-top:7px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis;">{progressTxt}</div>
          </div>
          {#if done}
            <button onclick={() => app.closeExport()} style="cursor:pointer; padding:10px 18px; border-radius:9px; border:none; background:#3fbf6f; color:#0e2a1a; font:600 13px 'IBM Plex Sans';">Done</button>
          {/if}
        {/if}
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
  .mksel {
    background: #1a1a1d;
    color: #cfcfd4;
    border: 1px solid #34343a;
    border-radius: 6px;
    padding: 5px 8px;
    font: 600 11.5px 'IBM Plex Mono', monospace;
    cursor: pointer;
    outline: none;
  }
</style>

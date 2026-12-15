<script lang="ts">
  import { app } from '$lib/state.svelte';

  let inputEl: HTMLInputElement | null = $state(null);
  let focused = false;

  $effect(() => {
    if (app.renameTarget !== null && inputEl && !focused) {
      focused = true;
      inputEl.focus();
      inputEl.select();
    }
    if (app.renameTarget === null) {
      focused = false;
    }
  });

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      app.commitRename();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      app.closeRename();
    }
  }

  function onBackdropKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      app.closeRename();
    }
  }
</script>

{#if app.renameTarget !== null}
  <div
    class="backdrop"
    role="button"
    tabindex="-1"
    aria-label="Close rename dialog"
    onclick={() => app.closeRename()}
    onkeydown={onBackdropKey}
    style="position:fixed; inset:0; z-index:58; background:rgba(8,8,10,.64); display:flex; align-items:center; justify-content:center;"
  >
    <div
      role="presentation"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
      style="width:444px; background:#1a1a1d; border:1px solid #2a2a2e; border-radius:13px; box-shadow:0 28px 80px rgba(0,0,0,.55); overflow:hidden;"
    >
      <div style="padding:18px 20px 4px; display:flex; align-items:flex-start; justify-content:space-between; gap:12px;">
        <div style="display:flex; align-items:center; gap:11px;">
          <div style="width:34px; height:34px; flex:none; border-radius:9px; background:rgba(63,191,111,.13); border:1px solid rgba(63,191,111,.28); display:flex; align-items:center; justify-content:center; color:#3fbf6f;">
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/></svg>
          </div>
          <div>
            <div style="font-size:16px; font-weight:600;">Rename session</div>
            <div style="font-size:11.5px; color:#7a7a82; margin-top:3px;">A display name stored with the session.</div>
          </div>
        </div>
        <button class="close-btn" onclick={() => app.closeRename()} style="flex:none; cursor:pointer; width:28px; height:28px; border-radius:7px; border:1px solid #2a2a2e; background:#222226; color:#8c8c93; font-size:16px; line-height:1;">×</button>
      </div>
      <div style="padding:16px 20px 20px;">
        <div style="font-size:11px; letter-spacing:.06em; text-transform:uppercase; color:#7a7a82; margin-bottom:9px;">Session name</div>
        <input
          bind:this={inputEl}
          type="text"
          bind:value={app.renameVal}
          onkeydown={onKey}
          placeholder="e.g. Sunday Service"
          style="width:100%; box-sizing:border-box; background:#111113; border:1px solid #3fbf6f; border-radius:8px; padding:11px 13px; font:500 14px 'IBM Plex Sans'; color:#e6e6e8; outline:none; box-shadow:0 0 0 3px rgba(63,191,111,.12);"
        />
        <div style="display:flex; align-items:center; gap:8px; margin-top:12px;">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="#5e5e66" stroke-width="1.8" stroke-linejoin="round"><path d="M7 3h7l4 4v14H7z"/><path d="M10 3v3M13 3v3"/></svg>
          <span class="mono" style="font-size:11px; color:#6a6a72;">Card folder {app.renameTarget} stays unchanged</span>
        </div>
      </div>
      <div style="padding:14px 20px; border-top:1px solid #2a2a2e; display:flex; align-items:center; gap:10px; justify-content:flex-end;">
        <button class="cancel-btn" onclick={() => app.closeRename()} style="cursor:pointer; padding:10px 16px; border-radius:9px; border:1px solid #34343a; background:#222226; color:#e6e6e8; font:600 13px 'IBM Plex Sans';">Cancel</button>
        <button class="save-btn" onclick={() => app.commitRename()} style="cursor:pointer; padding:10px 18px; border-radius:9px; border:none; background:#3fbf6f; color:#0e2a1a; font:600 13px 'IBM Plex Sans';">Save name</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .mono {
    font-family: 'IBM Plex Mono', monospace;
  }
  .close-btn:hover {
    background: #26262b;
    color: #cfcfd4;
  }
  .cancel-btn:hover {
    background: #26262b;
  }
  .save-btn:hover {
    background: #4ccb7c;
  }
</style>

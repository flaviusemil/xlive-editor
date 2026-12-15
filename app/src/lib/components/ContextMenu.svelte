<script lang="ts">
  import { app } from '$lib/state.svelte';

  const items = [
    { label: 'Rename', action: () => app.openRename(app.ctx!.folder) },
    {
      label: 'Export',
      action: () => {
        const f = app.ctx!.folder;
        app.closeCtx();
        app.select(f);
        app.openExport();
      },
    },
    { label: 'Duplicate', action: () => app.duplicateSession(app.ctx!.folder) },
    { label: 'Reveal X_LIVE folder', action: () => app.revealSession(app.ctx!.folder) },
  ];
</script>

{#if app.ctx}
  <div
    class="ctx-overlay"
    onclick={() => app.closeCtx()}
    oncontextmenu={(e) => { e.preventDefault(); app.closeCtx(); }}
    onkeydown={(e) => { if (e.key === 'Escape' || e.key === 'Enter' || e.key === ' ') { e.preventDefault(); app.closeCtx(); } }}
    role="button"
    tabindex="0"
    aria-label="Dismiss context menu"
  >
    <div
      class="ctx-card"
      style="left:{app.ctx.x}px; top:{Math.min(app.ctx.y, window.innerHeight - 230)}px;"
    >
      {#each items as it (it.label)}
        <button class="ctx-item" onclick={it.action}>{it.label}</button>
      {/each}
      <div class="ctx-divider"></div>
      <button class="ctx-item ctx-delete" onclick={() => app.deleteSession(app.ctx!.folder)}>Delete session</button>
    </div>
  </div>
{/if}

<style>
  .ctx-overlay {
    position: fixed;
    inset: 0;
    z-index: 60;
    border: none;
    background: transparent;
    padding: 0;
    margin: 0;
  }
  .ctx-card {
    position: fixed;
    width: 188px;
    background: #202024;
    border: 1px solid #34343a;
    border-radius: 9px;
    box-shadow: 0 16px 44px rgba(0, 0, 0, .55);
    padding: 5px;
  }
  .ctx-item {
    display: block;
    width: 100%;
    cursor: pointer;
    padding: 8px 10px;
    border-radius: 6px;
    font-size: 12.5px;
    color: #cfcfd4;
    border: none;
    background: transparent;
    text-align: left;
    font: inherit;
  }
  .ctx-item:hover {
    background: #2c2c32;
  }
  .ctx-divider {
    height: 1px;
    background: #34343a;
    margin: 5px 2px;
  }
  .ctx-delete {
    color: #e2473b;
  }
  .ctx-delete:hover {
    background: rgba(226, 71, 59, .12);
  }
</style>
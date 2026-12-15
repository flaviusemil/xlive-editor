<script lang="ts">
  import { app } from '$lib/state.svelte';
  import TitleBar from '$lib/components/TitleBar.svelte';
  import Launcher from '$lib/components/Launcher.svelte';
  import SessionRail from '$lib/components/SessionRail.svelte';
  import TransportBar from '$lib/components/TransportBar.svelte';
  import Timeline from '$lib/components/Timeline.svelte';
  import MarkerPanel from '$lib/components/MarkerPanel.svelte';
  import MixerDrawer from '$lib/components/MixerDrawer.svelte';
  import ContextMenu from '$lib/components/ContextMenu.svelte';
  import RenameDialog from '$lib/components/RenameDialog.svelte';
  import ExportDialog from '$lib/components/ExportDialog.svelte';
  import NewSessionDialog from '$lib/components/NewSessionDialog.svelte';
  import LinkDialog from '$lib/components/LinkDialog.svelte';

  // On mount: detect the OS (title bar) and scan for cards (launcher). The app
  // opens on the Launcher; choosing a card switches to the editor.
  let started = false;
  $effect(() => {
    if (!started) {
      started = true;
      app.detectOs();
      app.detectCards();
      app.listenEvents();
    }
  });

  // On selection change (only in the editor): fetch peaks + (re)load audio.
  $effect(() => {
    app.selId;
    app.loadPeaks();
    app.loadAudio();
  });

  // Space toggles play/pause in the editor — ignored while typing in a field.
  $effect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.code !== 'Space' && e.key !== ' ') return;
      if (app.view !== 'editor') return;
      const t = e.target as HTMLElement | null;
      const tag = t?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || t?.isContentEditable) return;
      e.preventDefault();
      void app.togglePlay();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });
</script>

<div
  style="width:100vw; min-width:1360px; height:100vh; background:#161618; overflow:hidden; color:#e6e6e8; display:flex; flex-direction:column;"
>
  <TitleBar />
  {#if app.view === 'launcher'}
    <Launcher />
  {:else}
    <div style="flex:1; display:flex; min-height:0;">
      <SessionRail />
      <div style="flex:1; display:flex; flex-direction:column; min-width:0; background:#161618;">
        <TransportBar />
        <div style="flex:1; display:flex; min-height:0;">
          <Timeline />
          <MarkerPanel />
        </div>
        <MixerDrawer />
      </div>
    </div>
  {/if}

  <ContextMenu />
  <RenameDialog />
  <ExportDialog />
  <NewSessionDialog />
  <LinkDialog />
</div>

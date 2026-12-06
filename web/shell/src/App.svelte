<script lang="ts">
  import { untrack } from "svelte";
  import type { Booted } from "./boot/boot.ts";
  import ReauthDialog from "./context/ReauthDialog.svelte";
  import type { ReauthRequest } from "./context/reauth.ts";
  import type { Shell } from "./context/shell.ts";
  import type { WindowEntry } from "./context/windows.ts";
  import ToastRegion from "./context/ToastRegion.svelte";
  import Desktop from "./desktop/Desktop.svelte";
  import Dock from "./dock/Dock.svelte";
  import { defaultPinned } from "./dock/dock.ts";
  import { type LoaderOptions, ModuleLoader } from "./loader/loader.ts";
  import ModuleView from "./loader/ModuleView.svelte";

  let {
    booted,
    shell,
    loaderOptions,
    apple,
  }: {
    booted: Booted;
    shell: Shell;
    loaderOptions: LoaderOptions;
    /** Whether `Mod` is ⌘ rather than Ctrl. */
    apple: boolean;
  } = $props();

  // The stored desktop state sets these with group 21.
  const pinned = $derived(defaultPinned(booted.manifest.modules));
  const position = "bottom";

  const loader = new ModuleLoader(untrack(() => loaderOptions));

  let reauth: ReauthRequest | null = $state(null);
  $effect(() => {
    reauth = shell.reauthRequest();
    return shell.onReauthRequest(() => {
      reauth = shell.reauthRequest();
    });
  });
</script>

<div class="shell dock-{position}">
  <div class="area">
    <Desktop
      windows={shell.windows}
      label="Desktop of {booted.manifest.household.name}"
    >
      {#snippet content(entry: WindowEntry)}
        <ModuleView
          module={entry.module}
          {loader}
          context={(signal: AbortSignal) => shell.context(entry.id, signal)}
          onclose={() => void shell.windows.close(entry.id)}
        />
      {/snippet}
    </Desktop>
  </div>
  <Dock
    windows={shell.windows}
    modules={booted.manifest.modules}
    {pinned}
    {position}
    {apple}
  />
</div>
<ToastRegion toasts={shell.toasts} />
<ReauthDialog request={reauth} />

<style>
  .shell {
    position: fixed;
    inset: 0;
    display: grid;
  }

  .dock-bottom {
    grid-template: "area" 1fr "dock" auto / 1fr;
  }

  .dock-left {
    grid-template: "dock area" 1fr / auto 1fr;
  }

  .dock-right {
    grid-template: "area dock" 1fr / 1fr auto;
  }

  .area {
    position: relative;
    grid-area: area;
    min-inline-size: 0;
    min-block-size: 0;
  }
</style>

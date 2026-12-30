<script lang="ts">
  import type { Shell } from "../../src/context/shell.ts";
  import Launcher from "../../src/launcher/Launcher.svelte";
  import {
    type LauncherApp,
    withDynamicApps,
  } from "../../src/launcher/apps.ts";
  import type { DynamicApps } from "../../src/launcher/dynamic.ts";

  let {
    shell,
    apps,
    discovery,
    onopen,
    fullscreen = false,
  }: {
    shell: Pick<Shell, "api" | "locale" | "objects" | "windows">;
    apps: readonly LauncherApp[];
    discovery: DynamicApps;
    onopen: (app: LauncherApp) => void;
    fullscreen?: boolean;
  } = $props();
  let open = $state(true);
  const allApps = $derived(withDynamicApps(apps, discovery.apps));
</script>

<button
  onclick={() => {
    open = true;
  }}
>
  Open launcher
</button>
<Launcher bind:open {shell} apps={allApps} {discovery} {onopen} {fullscreen} />

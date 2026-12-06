<script lang="ts">
  import { untrack } from "svelte";
  import type { Booted } from "./boot/boot.ts";
  import ReauthDialog from "./context/ReauthDialog.svelte";
  import type { ReauthRequest } from "./context/reauth.ts";
  import type { Shell } from "./context/shell.ts";
  import type { WindowEntry } from "./context/windows.ts";
  import ToastRegion from "./context/ToastRegion.svelte";
  import Desktop from "./desktop/Desktop.svelte";
  import { type LoaderOptions, ModuleLoader } from "./loader/loader.ts";
  import ModuleView from "./loader/ModuleView.svelte";

  // The dock arrives with group 20.
  let {
    booted,
    shell,
    loaderOptions,
  }: { booted: Booted; shell: Shell; loaderOptions: LoaderOptions } = $props();

  const loader = new ModuleLoader(untrack(() => loaderOptions));

  let reauth: ReauthRequest | null = $state(null);
  $effect(() => {
    reauth = shell.reauthRequest();
    return shell.onReauthRequest(() => {
      reauth = shell.reauthRequest();
    });
  });
</script>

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
<ToastRegion toasts={shell.toasts} />
<ReauthDialog request={reauth} />

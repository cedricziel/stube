<script lang="ts">
  import type { Booted } from "./boot/boot.ts";
  import ReauthDialog from "./context/ReauthDialog.svelte";
  import type { ReauthRequest } from "./context/reauth.ts";
  import type { Shell } from "./context/shell.ts";
  import ToastRegion from "./context/ToastRegion.svelte";

  // The windows and dock arrive with the frame (19.2) and the dock (20).
  let { booted, shell }: { booted: Booted; shell: Shell } = $props();

  let reauth: ReauthRequest | null = $state(null);
  $effect(() => {
    reauth = shell.reauthRequest();
    return shell.onReauthRequest(() => {
      reauth = shell.reauthRequest();
    });
  });
</script>

<main
  class="desktop"
  aria-label="Desktop of {booted.manifest.household.name}"
></main>
<ToastRegion toasts={shell.toasts} />
<ReauthDialog request={reauth} />

<style>
  .desktop {
    position: fixed;
    inset: 0;
    background: var(--desktop);
  }
</style>

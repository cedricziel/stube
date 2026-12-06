<script lang="ts">
  import { Button, EmptyState } from "@stube/ui";
  import type { LauncherApp } from "../launcher/apps.ts";

  let {
    apps,
    onlauncher,
    onopen,
  }: {
    /** The launcher's apps; module apps first, then system apps. */
    apps: readonly LauncherApp[];
    onlauncher: () => void;
    onopen: (app: LauncherApp) => void;
  } = $props();

  const hasModules = $derived(apps.some((app) => app.module));
  const admin = $derived(apps.find((app) => app.id === "system:admin"));
</script>

<div class="empty">
  {#if hasModules}
    <EmptyState
      icon="search"
      title="No apps open"
      description="Open an app from the launcher."
    >
      {#snippet actions()}
        <Button onclick={onlauncher}>Open launcher</Button>
      {/snippet}
    </EmptyState>
  {:else if admin}
    <EmptyState
      icon="admin"
      title="No apps yet"
      description="This household has no apps to open yet. Turn apps on in Admin, then reload Stube."
    >
      {#snippet actions()}
        <Button
          onclick={() => {
            onopen(admin);
          }}
        >
          Open Admin
        </Button>
      {/snippet}
    </EmptyState>
  {:else}
    <EmptyState
      icon="info"
      title="No apps yet"
      description="This household has no apps to open yet. Ask a household admin to turn some on."
    />
  {/if}
</div>

<style>
  .empty {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
  }
</style>

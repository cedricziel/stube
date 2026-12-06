<script lang="ts">
  import { Button, EmptyState } from "@stube/ui";
  import type { Windows } from "../context/windows.ts";
  import type { LauncherApp } from "../launcher/apps.ts";

  let {
    windows,
    apps,
    onlauncher,
    onopen,
  }: {
    windows: Windows;
    /** The launcher's apps; module apps first, then system apps. */
    apps: readonly LauncherApp[];
    onlauncher: () => void;
    onopen: (app: LauncherApp) => void;
  } = $props();

  const hasModules = $derived(apps.some((app) => app.module));
  const admin = $derived(apps.find((app) => app.id === "system:admin"));
</script>

{#if windows.entries().length === 0}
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
        description="No apps are turned on for this household. Turn them on in Admin."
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
        description="No apps are turned on for this household. Ask a household admin to turn them on."
      />
    {/if}
  </div>
{/if}

<style>
  .empty {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    pointer-events: none;
  }

  .empty > :global(*) {
    pointer-events: auto;
  }
</style>

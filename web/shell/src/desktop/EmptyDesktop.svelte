<script lang="ts">
  import { Button, EmptyState } from "@stube/ui";
  import type { LauncherApp } from "../launcher/apps.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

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
      title={t.desktop.none}
      description={t.desktop.noneAdvice}
    >
      {#snippet actions()}
        <Button onclick={onlauncher}>{t.desktop.openLauncher}</Button>
      {/snippet}
    </EmptyState>
  {:else if admin}
    <EmptyState
      icon="admin"
      title={t.desktop.noApps}
      description={t.desktop.noAppsAdmin}
    >
      {#snippet actions()}
        <Button
          onclick={() => {
            onopen(admin);
          }}
        >
          {t.desktop.openAdmin}
        </Button>
      {/snippet}
    </EmptyState>
  {:else}
    <EmptyState
      icon="info"
      title={t.desktop.noApps}
      description={t.desktop.noAppsMember}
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

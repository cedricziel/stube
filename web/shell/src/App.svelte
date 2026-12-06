<script lang="ts">
  import { untrack } from "svelte";
  import type { Booted } from "./boot/boot.ts";
  import type { DesktopState } from "./desktop/persist.ts";
  import ReauthDialog from "./context/ReauthDialog.svelte";
  import type { ReauthRequest } from "./context/reauth.ts";
  import type { Shell } from "./context/shell.ts";
  import type { WindowEntry } from "./context/windows.ts";
  import ToastRegion from "./context/ToastRegion.svelte";
  import Desktop from "./desktop/Desktop.svelte";
  import { Button, EmptyState, IconButton } from "@stube/ui";
  import AccountMenu from "./dock/AccountMenu.svelte";
  import Dock from "./dock/Dock.svelte";
  import { type LauncherApp, launcherApps } from "./launcher/apps.ts";
  import Launcher from "./launcher/Launcher.svelte";
  import { ShellKeys } from "./keys/keys.ts";
  import { cycleRegion } from "./keys/regions.ts";
  import ShortcutOverview from "./keys/ShortcutOverview.svelte";
  import { dockItems } from "./dock/dock.ts";
  import { type LoaderOptions, ModuleLoader } from "./loader/loader.ts";
  import ModuleView from "./loader/ModuleView.svelte";
  import { systemModule } from "./system.ts";

  let {
    booted,
    shell,
    desktop,
    loaderOptions,
    apple,
  }: {
    booted: Booted;
    shell: Shell;
    /** The restored desktop state, for the dock. */
    desktop: DesktopState;
    loaderOptions: LoaderOptions;
    /** Whether `Mod` is ⌘ rather than Ctrl. */
    apple: boolean;
  } = $props();

  const pinned = $derived(desktop.dock.pinned);
  let position = $state(untrack(() => desktop.dock.position));
  $effect(() =>
    shell.appearance.onChange((appearance) => {
      position = appearance.dock;
    }),
  );

  const apps = $derived(launcherApps(booted.manifest));
  let launcher = $state(false);
  let overview = $state(false);

  $effect(() =>
    new ShellKeys({
      windows: shell.windows,
      apple,
      dockApps: () =>
        dockItems(booted.manifest.modules, pinned, shell.windows).map(
          (item) => item.module,
        ),
      launcher: () => {
        launcher = true;
      },
      overview: () => {
        overview = true;
      },
      region: (step) => {
        cycleRegion(step, shell.windows.focusedEntry()?.id);
      },
      windowMenu: (id) => {
        const button = document.querySelector<HTMLElement>(
          `[data-window="${CSS.escape(id)}"] .title-bar [aria-haspopup="menu"]`,
        );
        // The button toggles the menu; pressing the shortcut again keeps it open.
        if (!button || button.getAttribute("aria-expanded") === "true") return;
        button.focus();
        button.click();
      },
    }).attach(window),
  );

  function openApp(app: LauncherApp): void {
    const module = app.module ?? systemModule(app);
    if (module) shell.windows.open(module);
    else shell.toasts.show(`${app.name} is not available yet.`);
  }
  const settings = $derived(apps.find((app) => app.id === "system:settings"));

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
        {#if entry.turnedOff}
          <div class="turned-off">
            <EmptyState
              icon="info"
              title="This app was turned off"
              description="It is no longer enabled for this household. The window closes when you use it."
            >
              {#snippet actions()}
                <Button onclick={() => void shell.windows.close(entry.id)}>
                  Close window
                </Button>
              {/snippet}
            </EmptyState>
          </div>
        {:else}
          <ModuleView
            module={entry.module}
            {loader}
            context={(signal: AbortSignal) => shell.context(entry.id, signal)}
            onclose={() => void shell.windows.close(entry.id)}
          />
        {/if}
      {/snippet}
    </Desktop>
  </div>
  <Dock
    windows={shell.windows}
    modules={booted.manifest.modules}
    {pinned}
    {position}
    {apple}
  >
    {#snippet start()}
      <IconButton
        label="Launcher"
        icon="search"
        size="lg"
        aria-haspopup="dialog"
        onclick={() => {
          launcher = true;
        }}
      />
    {/snippet}
    {#snippet end()}
      <AccountMenu
        account={shell.account}
        name={booted.session.display_name}
        household={booted.manifest.household}
        toasts={shell.toasts}
        onsettings={settings && openApp.bind(null, settings)}
        onshortcuts={() => {
          overview = true;
        }}
      />
    {/snippet}
  </Dock>
</div>
<Launcher bind:open={launcher} {apps} onopen={openApp} />
<ShortcutOverview bind:open={overview} {apple} />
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

  .turned-off {
    display: grid;
    place-items: center;
    block-size: 100%;
  }

  .area {
    position: relative;
    grid-area: area;
    min-inline-size: 0;
    min-block-size: 0;
  }
</style>

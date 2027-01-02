<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { Booted } from "./boot/boot.ts";
  import type { DesktopState } from "./desktop/persist.ts";
  import ReauthDialog from "./context/ReauthDialog.svelte";
  import type { ReauthRequest } from "./context/reauth.ts";
  import type { Shell } from "./context/shell.ts";
  import type { WindowEntry } from "./context/windows.ts";
  import ToastRegion from "./context/ToastRegion.svelte";
  import Desktop from "./desktop/Desktop.svelte";
  import Home from "./desktop/Home.svelte";
  import type { Counts } from "./desktop/today.ts";
  import {
    Button,
    EmptyState,
    IconButton,
    provideUiTexts,
    type UiTexts,
  } from "@stube/ui";
  import AccountMenu from "./dock/AccountMenu.svelte";
  import BottomBar from "./dock/BottomBar.svelte";
  import BackupNotice from "./notice/BackupNotice.svelte";
  import Dock from "./dock/Dock.svelte";
  import Mark from "./apps/Mark.svelte";
  import NotificationTray from "./dock/NotificationTray.svelte";
  import ProgressTray from "./dock/ProgressTray.svelte";
  import { compactQuery } from "./desktop/compact.ts";
  import { qualify } from "./context/windows.ts";
  import { syncLocation } from "./desktop/deeplink.ts";
  import {
    type LauncherApp,
    launcherApps,
    openLauncherApp,
    withDynamicApps,
  } from "./launcher/apps.ts";
  import { DynamicApps } from "./launcher/dynamic.ts";
  import Launcher from "./launcher/Launcher.svelte";
  import { ShellKeys } from "./keys/keys.ts";
  import { cycleRegion, dockControlAfter } from "./keys/regions.ts";
  import ShortcutOverview from "./keys/ShortcutOverview.svelte";
  import { dockItems, nameOf } from "./dock/dock.ts";
  import { type LoaderOptions, ModuleLoader } from "./loader/loader.ts";
  import ModuleView from "./loader/ModuleView.svelte";
  import { systemModule } from "./system.ts";
  import { texts } from "./texts/index.ts";

  const t = texts();

  let {
    booted,
    shell,
    desktop,
    loaderOptions,
    uiTexts,
    apple,
  }: {
    booted: Booted;
    shell: Shell;
    /** The restored desktop state, for the dock. */
    desktop: DesktopState;
    loaderOptions: LoaderOptions;
    /** The texts of the shared components, in the desktop's language. */
    uiTexts: UiTexts;
    /** Whether `Mod` is ⌘ rather than Ctrl. */
    apple: boolean;
  } = $props();

  provideUiTexts(untrack(() => uiTexts));

  const pinned = $derived(desktop.dock.pinned);
  /** The dock position chosen in Settings; compact mode always uses the bottom bar. */
  let chosenPosition = $state(untrack(() => desktop.dock.position));
  $effect(() =>
    shell.appearance.onChange((appearance) => {
      chosenPosition = appearance.dock;
    }),
  );
  const compact = compactQuery();
  const position = $derived(compact.current ? "bottom" : chosenPosition);
  $effect(() => {
    const value = compact.current;
    // Saving reads the windows; this effect must follow only the breakpoint.
    untrack(() => {
      shell.setCompact(value);
    });
  });

  $effect(() =>
    untrack(() =>
      syncLocation(shell.windows, window, {
        compact: () => compact.current,
        // Back past the first app.
        onhome: () => {
          shell.windows.showHome();
        },
      }),
    ),
  );

  const playing = $derived(shell.windows.playing);
  // Before the small player goes, while it still has the focus that would go with it.
  $effect.pre(() => {
    if (playing) return;
    const player = document.querySelector("[data-playing]");
    if (!player?.contains(document.activeElement)) return;
    const next = dockControlAfter(player);
    void tick().then(() => {
      if (document.activeElement === document.body) next?.focus();
    });
  });

  /** The name the dock shows for a module that reports progress. */
  function moduleName(id: string): string {
    const module = booted.manifest.modules.find((m) => m.id === id);
    return module ? nameOf(module) : id;
  }

  const apps = $derived(launcherApps(booted.manifest));
  const dynamic = untrack(
    () => new DynamicApps(shell, booted.manifest.modules),
  );
  const allApps = $derived(withDynamicApps(apps, dynamic.apps));
  $effect(() => {
    untrack(() => {
      dynamic.refresh();
    });
    return () => {
      dynamic.dispose();
    };
  });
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
    if (app.module) {
      openLauncherApp(shell.windows, app);
      return;
    }
    const module = systemModule(app);
    if (module) shell.windows.open(module);
  }
  /** Resolved afresh, so that nothing whose access ended opens from an old answer. */
  function openObject(id: string): void {
    void shell.objects.open(id).catch((error: unknown) => {
      console.error(error);
      shell.toasts.show(t.opening.noItem, { kind: "error" });
    });
  }
  function openLink(link: string): void {
    void shell.objects.open({ id: "", type: "", deep_link: link });
  }
  /** What Home says about today, once it is read. */
  let today = $state.raw<Counts>();
  const nameOfApp = (id: string) => apps.find((app) => app.id === id)?.name;
  function openBackups(): void {
    const app = apps.find((a) => a.id === "system:admin");
    const module = app && systemModule(app);
    if (module)
      shell.windows.open(module, {
        route: qualify(module.id, "/overview"),
      });
  }
  const settings = $derived(apps.find((app) => app.id === "system:settings"));
  const notes = $derived(apps.find((app) => app.id === "notes"));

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
    <!-- Only those offered Admin can administer the instance; the server still decides. -->
    {#if booted.manifest.system_apps.includes("admin")}
      <BackupNotice
        api={shell.api}
        account={booted.session.account_id}
        onopen={openBackups}
      />
    {/if}
    <div class="desk">
      <Desktop
        windows={shell.windows}
        label={t.desktop.label(booted.manifest.household.name)}
        compact={compact.current}
      >
        {#snippet empty()}
          <Home
            apps={allApps}
            name={booted.session.display_name}
            household={booted.manifest.household.name}
            locale={shell.locale}
            {today}
            onopen={openApp}
          >
            {#snippet parts()}
              {#await import("./desktop/Parts.svelte") then { default: Parts }}
                <Parts
                  api={shell.quietApi}
                  account={booted.session.account_id}
                  household={booted.session.household_id}
                  locale={shell.locale}
                  photos={apps.some((app) => app.id === "photos")}
                  files={apps.some((app) => app.id === "files")}
                  calendar={nameOfApp("calendar")}
                  tasks={nameOfApp("tasks")}
                  onopen={openObject}
                  onlink={openLink}
                  ontoday={(counts: Counts | undefined) => {
                    today = counts;
                  }}
                />
              {/await}
            {/snippet}
          </Home>
        {/snippet}
        {#snippet content(entry: WindowEntry)}
          {#if entry.turnedOff}
            <div class="turned-off">
              <EmptyState
                icon="info"
                title={t.opening.turnedOff}
                description={t.opening.turnedOffAdvice}
              >
                {#snippet actions()}
                  <Button onclick={() => void shell.windows.close(entry.id)}>
                    {t.common.closeWindow}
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
              words={{
                failed: t.opening.stopped,
                unfit: t.opening.unfit,
                tryAgain: t.common.tryAgain,
                closeWindow: t.common.closeWindow,
              }}
            />
          {/if}
        {/snippet}
      </Desktop>
    </div>
  </div>
  {#snippet player()}
    {#if playing}
      {#await import("./dock/MiniPlayer.svelte") then { default: MiniPlayer }}
        <MiniPlayer
          sound={playing.sound}
          cover={playing.cover}
          app={moduleName(shell.windows.get(playing.id)?.module.id ?? "")}
          place={compact.current
            ? "phone"
            : position === "bottom"
              ? "dock"
              : "side"}
          onshow={() => {
            const { id, sound } = playing;
            shell.windows.focus(id);
            sound.show();
          }}
        />
      {/await}
    {/if}
  {/snippet}
  {#snippet end(captioned: boolean)}
    {#if !captioned}{@render player()}{/if}
    <ProgressTray progress={shell.progress} {moduleName} {captioned} />
    <NotificationTray
      {captioned}
      enabled={booted.manifest.features.notifications}
      api={shell.api}
      objects={shell.objects}
      locale={shell.locale}
    />
    <AccountMenu
      {captioned}
      account={shell.account}
      name={booted.session.display_name}
      household={booted.manifest.household}
      toasts={shell.toasts}
      onsettings={settings && openApp.bind(null, settings)}
      onnotes={notes && openApp.bind(null, notes)}
      onshortcuts={() => {
        overview = true;
      }}
    />
  {/snippet}
  {#if compact.current}
    {@render player()}
    <BottomBar
      windows={shell.windows}
      onhome={() => {
        shell.windows.showHome();
      }}
      onsearch={() => {
        launcher = true;
      }}
      {end}
    />
  {:else}
    <Dock
      windows={shell.windows}
      modules={booted.manifest.modules}
      {pinned}
      {position}
      {apple}
      locale={shell.locale}
      {end}
      onsearch={() => {
        launcher = true;
      }}
    >
      {#snippet start()}
        {#snippet mark()}<Mark />{/snippet}
        <IconButton
          label={t.common.launcher}
          icon="household"
          face={mark}
          size="lg"
          aria-haspopup="dialog"
          onclick={() => {
            launcher = true;
          }}
        />
      {/snippet}
    </Dock>
  {/if}
</div>
<Launcher
  {shell}
  bind:open={launcher}
  apps={allApps}
  discovery={dynamic}
  onopen={openApp}
  fullscreen={compact.current}
/>
<ShortcutOverview bind:open={overview} {apple} />
<ToastRegion toasts={shell.toasts} words={t.toasts} />
<ReauthDialog request={reauth} />

<style>
  .shell {
    position: fixed;
    inset: 0;
    display: grid;
    background:
      linear-gradient(var(--desktop-tile) 1px, transparent 1px),
      linear-gradient(90deg, var(--desktop-tile) 1px, transparent 1px),
      var(--desktop);
    background-size: var(--space-8) var(--space-8);
  }

  .dock-bottom {
    grid-template: "area" 1fr "playing" auto "dock" auto / 1fr;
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
    display: flex;
    flex-direction: column;
    grid-area: area;
    min-inline-size: 0;
    min-block-size: 0;
  }

  .desk {
    position: relative;
    flex: 1;
    min-block-size: 0;
  }
</style>

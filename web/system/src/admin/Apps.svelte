<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Switch, TextField } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import { call, explain, listAll } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import type { HouseholdModule } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  interface App {
    readonly id: string;
    /** The nav name, kept after turning the app off, which drops its surface. */
    name: string;
    enabled: boolean;
    /** Ids of the apps whose content this one may read. */
    readonly reads: readonly string[];
  }

  let apps: App[] = $state([]);
  /** Apps whose switch waits for the server's answer. */
  const saving = new SvelteSet<string>();
  let failure: string | null = $state(null);
  /** The app whose data deletion waits for the typed name. */
  let purging: App | null = $state(null);
  let typed = $state("");
  let purgeFailure: string | null = $state(null);
  let busy = $state(false);

  const path = (app: App) => `/household/modules/${encodeURIComponent(app.id)}`;

  async function load(): Promise<void> {
    const items = await listAll<HouseholdModule>(
      ctx.api,
      "/household/modules",
      ctx.signal,
    );
    apps = items.map((m) => ({
      id: m.id,
      name: m.surface?.nav?.name ?? m.id,
      enabled: m.enabled,
      // `files/file` is read from Files: the type's prefix is the owning module.
      reads: [
        ...new Set(
          (m.content_reads ?? []).map((type) => type.split("/")[0] ?? type),
        ),
      ],
    }));
  }

  /** Current names, so a reader's line follows an app renamed by turning it on. */
  const nameOf = (id: string) => apps.find((a) => a.id === id)?.name ?? id;

  async function toggle(app: App, enabled: boolean): Promise<void> {
    saving.add(app.id);
    failure = null;
    try {
      const { data } = await call<HouseholdModule | undefined>(
        ctx.api,
        "PUT",
        path(app),
        { body: { enabled }, signal: ctx.signal },
      );
      // Turning an app on brings back its surface and so its name.
      const name = data?.surface?.nav?.name;
      if (name) app.name = name;
      ctx.toast(
        `${app.name} is ${enabled ? "on" : "off"}. Members' docks update when they next load Stube.`,
      );
    } catch (error) {
      app.enabled = !enabled;
      failure = explain(error);
    } finally {
      saving.delete(app.id);
    }
  }

  function askPurge(app: App): void {
    purging = app;
    typed = "";
    purgeFailure = null;
  }

  async function purge(): Promise<void> {
    const app = purging;
    if (!app || busy || typed !== app.name) return;
    busy = true;
    purgeFailure = null;
    try {
      await call(ctx.api, "DELETE", `${path(app)}/data`, {
        signal: ctx.signal,
      });
      ctx.toast(`Deleting the data of ${app.name}.`);
      if (purging === app) purging = null;
    } catch (error) {
      // The dialog may have been closed while the request was on its way.
      if (purging === app) purgeFailure = explain(error);
      else failure = explain(error);
    } finally {
      busy = false;
    }
  }
</script>

<h2 class="type-title">Apps</h2>
<Loaded {load}>
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
  <ul class="list">
    {#each apps as app (app.id)}
      <li class="row">
        <div class="text">
          <Switch
            label={app.name}
            bind:checked={app.enabled}
            disabled={saving.has(app.id)}
            onchange={(on: boolean) => void toggle(app, on)}
          />
          {#if app.reads.length > 0}
            <span class="type-meta muted">
              Can read: {app.reads.map(nameOf).join(", ")}
            </span>
          {/if}
        </div>
        {#if ctx.session.role === "owner" && !app.enabled}
          <Button
            variant="danger"
            aria-label="Delete data of {app.name}"
            disabled={saving.has(app.id)}
            onclick={() => {
              askPurge(app);
            }}
          >
            Delete data
          </Button>
        {/if}
      </li>
    {/each}
  </ul>
</Loaded>

<Dialog
  bind:open={
    () => purging !== null,
    (open) => {
      if (!open) purging = null;
    }
  }
  title="Delete all data of {purging?.name ?? ''}?"
  description="Everything the household stored in this app is deleted for good. Export what you want to keep first."
>
  <TextField label="Type {purging?.name ?? ''} to confirm" bind:value={typed} />
  {#if purgeFailure}
    <p class="error" role="alert">{purgeFailure}</p>
  {/if}
  {#snippet actions()}
    <Button
      onclick={() => {
        purging = null;
      }}
    >
      Cancel
    </Button>
    <Button
      variant="danger"
      loading={busy}
      disabled={typed !== purging?.name}
      onclick={() => void purge()}
    >
      Delete data
    </Button>
  {/snippet}
</Dialog>

<style>
  .list {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    display: flex;
    gap: var(--space-4);
    align-items: center;
    padding-block: var(--space-3);
    border-block-end: 1px solid var(--line);
  }

  .text {
    display: grid;
    flex: 1;
    gap: var(--space-1);
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    margin: 0;
    color: var(--danger);
  }
</style>

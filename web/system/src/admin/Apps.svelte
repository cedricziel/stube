<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Switch, TextField } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import { apiClient, explain } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

  let { ctx }: { ctx: ModuleContext } = $props();

  interface App {
    readonly id: string;
    readonly name: string;
    /** False for a module that is off and has nothing a member could use yet. */
    readonly offered: boolean;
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

  async function load(): Promise<void> {
    const items = (
      await apiClient(ctx.api).GET("/api/v1/household/modules", {
        signal: ctx.signal,
      })
    ).data.items;
    apps = items.map((m) => ({
      id: m.id,
      name: m.names?.[t.language] ?? m.name ?? m.id,
      offered: m.enabled || m.name !== undefined || m.protocols.length > 0,
      enabled: m.enabled,
      // `files/file` is read from Files: the type's prefix is the owning module.
      reads: [
        ...new Set(
          (m.content_reads ?? []).map((type) => type.split("/")[0] ?? type),
        ),
      ],
    }));
  }

  const nameOf = (id: string) => apps.find((a) => a.id === id)?.name ?? id;

  async function toggle(app: App, enabled: boolean): Promise<void> {
    saving.add(app.id);
    failure = null;
    try {
      await apiClient(ctx.api).PUT("/api/v1/household/modules/{id}", {
        params: { path: { id: app.id } },
        body: { enabled },
        signal: ctx.signal,
      });
      ctx.toast(t.apps.changed(app.name, enabled));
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
      await apiClient(ctx.api).DELETE("/api/v1/household/modules/{id}/data", {
        params: { path: { id: app.id } },
        signal: ctx.signal,
      });
      ctx.toast(t.apps.deleting(app.name));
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

<h2 class="type-title">{t.admin.sections.apps}</h2>
<p class="intro">{t.admin.intros.apps}</p>
<Loaded {load}>
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
  <ul class="list card">
    {#each apps.filter((a) => a.offered) as app (app.id)}
      <li class="row">
        <div class="text">
          <Switch
            label={app.name}
            description={app.reads.length > 0
              ? t.apps.reads(app.reads.map(nameOf).join(", "))
              : undefined}
            bind:checked={app.enabled}
            disabled={saving.has(app.id)}
            onchange={(on: boolean) => void toggle(app, on)}
          />
        </div>
        {#if ctx.session.role === "owner" && !app.enabled}
          <Button
            variant="danger-outline"
            aria-label={t.apps.deleteDataOf(app.name)}
            disabled={saving.has(app.id)}
            onclick={() => {
              askPurge(app);
            }}
          >
            {t.apps.deleteData}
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
  title={t.apps.deleteQuestion(purging?.name ?? "")}
  description={t.apps.deleteEffect}
>
  <TextField
    label={t.apps.typeToConfirm(purging?.name ?? "")}
    bind:value={typed}
  />
  {#if purgeFailure}
    <p class="error" role="alert">{purgeFailure}</p>
  {/if}
  {#snippet actions()}
    <Button
      onclick={() => {
        purging = null;
      }}
    >
      {t.common.cancel}
    </Button>
    <Button
      variant="danger"
      loading={busy}
      disabled={typed !== purging?.name}
      onclick={() => void purge()}
    >
      {t.apps.deleteData}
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
    justify-items: start;
  }

  .error {
    margin: 0;
    color: var(--danger);
  }
</style>

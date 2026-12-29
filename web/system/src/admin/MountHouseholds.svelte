<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Checkbox, Dialog } from "@stube/ui";
  import { call, explain, listAll } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import type { AdminHousehold, AdminMount } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  /** What a list holds instead of households when it admits all of them. */
  const EVERYONE = "*";

  // Reading the list needs an admin sign-in, so it waits until it is asked for.
  let managing = $state(false);
  let mounts: readonly AdminMount[] = $state.raw([]);
  /** Every household, by the UUID the lists hold. */
  let households: readonly AdminHousehold[] = $state.raw([]);
  /** The folder the dialog is about, and what is ticked for it. */
  let editing = $state.raw<AdminMount | null>(null);
  let everyone = $state(false);
  let chosen: readonly string[] = $state.raw([]);
  let refusal: string | null = $state(null);
  let busy = $state(false);

  const locale = $derived(ctx.session.locale);

  async function load(): Promise<void> {
    const [folders, homes] = await Promise.all([
      listAll<AdminMount>(ctx.api, "/admin/files/mounts", ctx.signal),
      listAll<AdminHousehold>(ctx.api, "/admin/households", ctx.signal),
    ]);
    mounts = folders;
    const { compare } = new Intl.Collator(locale);
    households = homes
      .map(({ id, name }) => ({ id: id.slice(id.lastIndexOf(":") + 1), name }))
      .sort((left, right) => compare(left.name, right.name));
  }

  function audienceOf(mount: AdminMount): string {
    const allowed = [...mount.configured_households, ...mount.admin_households];
    if (allowed.includes(EVERYONE)) return "Every household";
    const names = households
      .filter((home) => allowed.includes(home.id))
      .map((home) => home.name);
    return names.length === 0
      ? "No household yet"
      : new Intl.ListFormat(locale).format(names);
  }

  function edit(mount: AdminMount): void {
    everyone = mount.admin_households.includes(EVERYONE);
    chosen = mount.admin_households.filter((id) => id !== EVERYONE);
    refusal = null;
    editing = mount;
  }

  async function save(mount: AdminMount): Promise<void> {
    if (busy) return;
    busy = true;
    refusal = null;
    try {
      const { data } = await call<AdminMount>(
        ctx.api,
        "PUT",
        `/admin/files/mounts/${encodeURIComponent(mount.id)}/households`,
        {
          body: { households: everyone ? [EVERYONE] : chosen },
          signal: ctx.signal,
        },
      );
      mounts = mounts.map((each) => (each.id === data.id ? data : each));
      ctx.toast(`${data.id}: ${audienceOf(data)}.`);
      if (editing === mount) editing = null;
    } catch (error) {
      if (editing === mount) refusal = explain(error);
      else
        ctx.toast(`${mount.id} was not changed: ${explain(error)}`, {
          kind: "error",
        });
    } finally {
      busy = false;
    }
  }
</script>

<section>
  <h3 class="type-heading">Folders on the server's disks</h3>
  <p class="type-meta muted">
    Choose which households may show a folder in Files. Their owners and admins
    then attach it under Mounts. Stube never changes the files in it.
  </p>
  {#if !managing}
    <div>
      <Button onclick={() => (managing = true)}>Show folders</Button>
    </div>
  {:else}
    <Loaded {load}>
      {#if mounts.length === 0}
        <p class="type-meta">
          The server's settings file names no folders yet. The guide "Mounted
          folders" describes how to add one.
        </p>
      {:else}
        <ul aria-label="Folders">
          {#each mounts as mount (mount.id)}
            <li class="row">
              <div class="text">
                <span class="type-body-strong">{mount.id}</span>
                <span class="type-meta muted">{mount.path}</span>
                <span class="type-meta">{audienceOf(mount)}</span>
                {#if mount.overlaps_server_folders}
                  <span class="type-meta">
                    Stube does not open this folder, because it overlaps the one
                    where Stube keeps its own data. Name another folder in the
                    settings file, then restart Stube.
                  </span>
                {:else if mount.state_at_startup === "missing"}
                  <span class="type-meta">
                    This folder was not there when Stube started. Check its
                    disk.
                  </span>
                {/if}
              </div>
              {#if mount.configured_households.includes(EVERYONE)}
                <span class="type-meta muted"> Set in the settings file </span>
              {:else}
                <Button
                  aria-label="Choose households for {mount.id}"
                  onclick={() => {
                    edit(mount);
                  }}
                >
                  Choose households
                </Button>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </Loaded>
  {/if}
</section>

<Dialog
  bind:open={
    () => editing !== null,
    (open) => {
      if (!open) editing = null;
    }
  }
  title="Who may use {editing?.id ?? ''}?"
  description="A household you take away can no longer use the folder. The files on the disk stay."
>
  {#if editing}
    {@const mount = editing}
    <div class="choices" role="group" aria-label="Households">
      <Checkbox
        label="Every household"
        description="Those added later too."
        bind:checked={everyone}
      />
      {#each households as home (home.id)}
        {@const fixed = mount.configured_households.includes(home.id)}
        <Checkbox
          label={home.name}
          {...fixed ? { description: "Set in the settings file." } : {}}
          checked={everyone || fixed || chosen.includes(home.id)}
          disabled={everyone || fixed}
          onchange={(checked) => {
            chosen = checked
              ? [...chosen, home.id]
              : chosen.filter((id) => id !== home.id);
          }}
        />
      {/each}
    </div>
  {/if}
  {#if refusal}
    <p class="error" role="alert">{refusal}</p>
  {/if}
  {#snippet actions()}
    <Button onclick={() => (editing = null)}>Cancel</Button>
    <Button
      variant="primary"
      loading={busy}
      onclick={() => {
        if (editing) void save(editing);
      }}
    >
      Save
    </Button>
  {/snippet}
</Dialog>

<style>
  section {
    display: grid;
    gap: var(--space-2);
  }

  ul {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-4);
    align-items: center;
    padding-block: var(--space-3);
    border-block-end: 1px solid var(--line);
  }

  .text {
    display: grid;
    flex: 1 1 14rem;
    gap: var(--space-1);
    overflow-wrap: anywhere;
  }

  .choices {
    display: grid;
    gap: var(--space-3);
    justify-items: start;
  }

  h3,
  p {
    margin: 0;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }
</style>

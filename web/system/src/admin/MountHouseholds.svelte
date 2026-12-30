<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import type { ApiAnswer } from "@stube/sdk/client";
  import { Button, Checkbox, Dialog, MenuButton, TextField } from "@stube/ui";
  import { apiClient, asProblem, explain, RetryKey } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import AddFolder from "./AddFolder.svelte";
  import type { AdminHousehold, AdminMount, MountRoot } from "./api.ts";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

  let { ctx }: { ctx: ModuleContext } = $props();

  /** What a list holds instead of households when it admits all of them. */
  const EVERYONE = "*";

  // Reading the list needs an admin sign-in, so it waits until it is asked for.
  let managing = $state(false);
  let mounts: readonly AdminMount[] = $state.raw([]);
  /** The version of `mounts`, so no change undoes one that is not on the screen. */
  let version: string | null = null;
  /** Every household, by the UUID the lists hold. */
  let households: readonly AdminHousehold[] = $state.raw([]);
  /** The folder the dialog is about, and what is ticked for it. */
  let editing = $state.raw<AdminMount | null>(null);
  let everyone = $state(false);
  let chosen: readonly string[] = $state.raw([]);
  let refusal: string | null = $state(null);
  let busy = $state(false);
  /** The top folders the settings file names; without one, no folder can be added here. */
  let roots: readonly MountRoot[] = $state.raw([]);
  let adding = $state(false);
  let renaming = $state.raw<AdminMount | null>(null);
  let label = $state("");
  const vouching = new RetryKey();
  let removing = $state.raw<AdminMount | null>(null);

  const locale = $derived(ctx.session.locale);
  const client = $derived(apiClient(ctx.api));

  async function refresh(): Promise<void> {
    const { data, response } = await client.GET("/api/v1/admin/files/mounts", {
      signal: ctx.signal,
    });
    mounts = data.items;
    version = response.headers.get("ETag");
  }

  async function load(): Promise<void> {
    const [, homes, tops] = await Promise.all([
      refresh(),
      client.GET("/api/v1/admin/households", { signal: ctx.signal }),
      client.GET("/api/v1/admin/files/mount-roots", { signal: ctx.signal }),
    ]);
    roots = tops.data.items;
    const { compare } = new Intl.Collator(locale);
    households = homes.data.items
      .map(({ id, name }) => ({ id: id.slice(id.lastIndexOf(":") + 1), name }))
      .sort((left, right) => compare(left.name, right.name));
  }

  function audienceOf(mount: AdminMount): string {
    const allowed = [...mount.configured_households, ...mount.admin_households];
    if (allowed.includes(EVERYONE)) return t.serverFolders.everyone;
    const names = households
      .filter((home) => allowed.includes(home.id))
      .map((home) => home.name);
    return names.length === 0
      ? t.serverFolders.nobody
      : new Intl.ListFormat(locale).format(names);
  }

  function edit(mount: AdminMount): void {
    everyone = mount.admin_households.includes(EVERYONE);
    chosen = mount.admin_households.filter((id) => id !== EVERYONE);
    refusal = null;
    editing = mount;
  }

  function show({ data, response }: ApiAnswer<AdminMount>): void {
    mounts = mounts.map((each) => (each.id === data.id ? data : each));
    version = response.headers.get("ETag");
  }

  /**
   * What to say about a refused change of `mount`. When another admin was faster, the list
   * and the open dialog then show what is there now. `null` when everything was said.
   */
  async function refused(
    mount: AdminMount,
    error: unknown,
  ): Promise<string | null> {
    if (asProblem(error).type !== "urn:stube:problem:precondition-failed")
      return explain(error);
    try {
      await refresh();
    } catch (again) {
      return explain(again);
    }
    const now = mounts.find((each) => each.id === mount.id);
    if (now === undefined) {
      editing = renaming = removing = null;
      ctx.toast(t.serverFolders.goneMeanwhile(mount.label), { kind: "error" });
      return null;
    }
    if (editing?.id === now.id) edit(now);
    if (renaming?.id === now.id) renaming = now;
    if (removing?.id === now.id) removing = now;
    return t.serverFolders.changedMeanwhile;
  }

  /** The version on the screen, so that a change undoes nothing unseen. */
  const unchanged = () => (version === null ? {} : { "If-Match": version });

  const onto = (mount: AdminMount) => ({
    params: { path: { id: mount.id }, header: unchanged() },
    signal: ctx.signal,
  });

  /** Sends one change of `mount`; what went wrong is said in the open dialog. */
  async function send(
    mount: AdminMount,
    request: () => Promise<ApiAnswer<AdminMount> | ApiAnswer<never>>,
  ): Promise<boolean> {
    if (busy) return false;
    busy = true;
    refusal = null;
    try {
      const answer = await request();
      vouching.settle();
      if (answer.data) show(answer);
      return true;
    } catch (error) {
      vouching.settle(asProblem(error));
      refusal = await refused(mount, error);
      return false;
    } finally {
      busy = false;
    }
  }

  async function rename(mount: AdminMount): Promise<void> {
    const body = { label: label.trim() };
    const request = () =>
      client.PUT("/api/v1/admin/files/mounts/{id}", { body, ...onto(mount) });
    if (await send(mount, request)) renaming = null;
  }

  async function remove(mount: AdminMount): Promise<void> {
    const request = () =>
      client.DELETE("/api/v1/admin/files/mounts/{id}", onto(mount));
    if (!(await send(mount, request))) return;
    mounts = mounts.filter((each) => each.id !== mount.id);
    removing = null;
    ctx.toast(t.serverFolders.removed(mount.label));
    await refresh().catch(() => undefined);
  }

  async function vouch(mount: AdminMount): Promise<void> {
    const key = vouching.for(mount.id);
    const request = () =>
      client.POST("/api/v1/admin/files/mounts/{id}/confirm", {
        params: {
          path: { id: mount.id },
          header: { ...unchanged(), "Idempotency-Key": key },
        },
        signal: ctx.signal,
      });
    if (await send(mount, request)) return;
    if (refusal !== null)
      ctx.toast(t.serverFolders.notChanged(mount.label, refusal), {
        kind: "error",
      });
  }

  async function added(mount: AdminMount): Promise<void> {
    mounts = [...mounts, mount];
    adding = false;
    await refresh().catch(() => undefined);
    ctx.toast(t.serverFolders.added(mount.label));
    // Nobody can use it before a household is chosen, so that comes next.
    edit(mounts.find((each) => each.id === mount.id) ?? mount);
  }

  const menuOf = (mount: AdminMount) => [
    {
      id: "rename",
      label: t.serverFolders.renameMenu,
      onselect: () => {
        label = mount.label;
        refusal = null;
        renaming = mount;
      },
    },
    {
      id: "remove",
      label: t.serverFolders.removeMenu,
      danger: true,
      onselect: () => {
        refusal = null;
        removing = mount;
      },
    },
  ];

  async function save(mount: AdminMount): Promise<void> {
    if (busy) return;
    busy = true;
    refusal = null;
    try {
      const answer = await client.PUT(
        "/api/v1/admin/files/mounts/{id}/households",
        {
          body: { households: everyone ? [EVERYONE] : [...chosen] },
          ...onto(mount),
        },
      );
      show(answer);
      ctx.toast(
        t.serverFolders.changed(answer.data.label, audienceOf(answer.data)),
      );
      if (editing === mount) editing = null;
    } catch (error) {
      const why = await refused(mount, error);
      if (editing?.id === mount.id) refusal = why;
      else if (why !== null)
        ctx.toast(t.serverFolders.notChanged(mount.label, why), {
          kind: "error",
        });
    } finally {
      busy = false;
    }
  }
</script>

<section class="card">
  <h3 class="type-heading">{t.serverFolders.title}</h3>
  <p class="type-body muted">
    {t.serverFolders.intro}
  </p>
  {#if !managing}
    <div>
      <Button onclick={() => (managing = true)}>{t.serverFolders.show}</Button>
    </div>
  {:else}
    <Loaded {load}>
      {#if mounts.length === 0}
        <p class="type-body muted">
          {roots.length > 0 ? t.serverFolders.noneYet : t.serverFolders.none}
        </p>
      {:else}
        <ul aria-label={t.serverFolders.list}>
          {#each mounts as mount (mount.id)}
            <li class="row">
              <div class="text">
                <span class="name">{mount.label}</span>
                <span class="type-meta muted">{mount.path}</span>
                <span class="type-meta">{audienceOf(mount)}</span>
                {#if mount.overlaps_server_folders}
                  <span class="type-meta">
                    {mount.added
                      ? t.serverFolders.addedOverlaps
                      : t.serverFolders.overlaps}
                  </span>
                {:else if mount.added?.withheld === "top_folder_gone"}
                  <span class="type-meta">
                    {t.serverFolders.diskGone(mount.added.root)}
                  </span>
                {:else if mount.added?.withheld === "restored"}
                  <span class="type-meta">
                    {t.serverFolders.restored}
                  </span>
                {:else if mount.added && mount.state_at_startup === "missing"}
                  <span class="type-meta">
                    {t.serverFolders.missingNow}
                  </span>
                {:else if mount.state_at_startup === "missing"}
                  <span class="type-meta">
                    {t.serverFolders.missing}
                  </span>
                {:else if mount.state_at_startup === "unreadable"}
                  <span class="type-meta">
                    {mount.added
                      ? t.serverFolders.unreadableNow
                      : t.serverFolders.unreadable}
                  </span>
                {/if}
              </div>
              {#if mount.added?.withheld === "restored"}
                <Button
                  aria-label={t.serverFolders.useFolder(mount.label)}
                  loading={busy}
                  onclick={() => void vouch(mount)}
                >
                  {t.serverFolders.use}
                </Button>
              {/if}
              {#if mount.configured_households.includes(EVERYONE)}
                <span class="type-meta muted">{t.serverFolders.fixed}</span>
              {:else}
                <Button
                  aria-label={t.serverFolders.chooseFor(mount.label)}
                  onclick={() => {
                    edit(mount);
                  }}
                >
                  {t.serverFolders.choose}
                </Button>
              {/if}
              {#if mount.added}
                <MenuButton
                  label={t.serverFolders.more(mount.label)}
                  icon="more"
                  variant="quiet"
                  items={menuOf(mount)}
                />
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
      {#if roots.length > 0}
        <div>
          <Button onclick={() => (adding = true)}>
            {t.serverFolders.addMenu}
          </Button>
        </div>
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
  title={t.serverFolders.question(editing?.label ?? "")}
  description={t.serverFolders.effect}
>
  {#if editing}
    {@const mount = editing}
    <div class="choices" role="group" aria-label={t.serverFolders.households}>
      <Checkbox
        label={t.serverFolders.everyone}
        description={t.serverFolders.everyoneAdvice}
        bind:checked={everyone}
      />
      {#each households as home (home.id)}
        {@const fixed = mount.configured_households.includes(home.id)}
        <Checkbox
          label={home.name}
          {...fixed ? { description: t.serverFolders.fixedHousehold } : {}}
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
    <Button onclick={() => (editing = null)}>{t.common.cancel}</Button>
    <Button
      variant="primary"
      loading={busy}
      onclick={() => {
        if (editing) void save(editing);
      }}
    >
      {t.common.save}
    </Button>
  {/snippet}
</Dialog>

{#if adding}
  <AddFolder {ctx} {roots} onadded={added} onclose={() => (adding = false)} />
{/if}

<Dialog
  bind:open={
    () => renaming !== null,
    (open) => {
      if (!open) renaming = null;
    }
  }
  title={t.serverFolders.renameTitle(renaming?.label ?? "")}
  description={t.serverFolders.renameEffect}
>
  <TextField label={t.serverFolders.name} maxlength={80} bind:value={label} />
  {#if refusal}<p class="error" role="alert">{refusal}</p>{/if}
  {#snippet actions()}
    <Button onclick={() => (renaming = null)}>{t.common.cancel}</Button>
    <Button
      variant="primary"
      loading={busy}
      disabled={label.trim() === ""}
      onclick={() => {
        if (renaming) void rename(renaming);
      }}
    >
      {t.serverFolders.rename}
    </Button>
  {/snippet}
</Dialog>

<Dialog
  bind:open={
    () => removing !== null,
    (open) => {
      if (!open) removing = null;
    }
  }
  title={t.serverFolders.removeTitle(removing?.label ?? "")}
  description={t.serverFolders.removeEffect}
>
  {#if removing}
    <p>
      {removing.admin_households.length === 0
        ? t.serverFolders.unused
        : removing.admin_households.includes(EVERYONE)
          ? t.serverFolders.usedByAll
          : t.serverFolders.used(audienceOf(removing))}
    </p>
    <p>
      {t.serverFolders.addedAgain}
    </p>
  {/if}
  {#if refusal}<p class="error" role="alert">{refusal}</p>{/if}
  {#snippet actions()}
    <Button onclick={() => (removing = null)}>{t.common.cancel}</Button>
    <Button
      variant="danger"
      loading={busy}
      onclick={() => {
        if (removing) void remove(removing);
      }}
    >
      {t.serverFolders.remove}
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

  .name {
    font: var(--type-body-strong);
  }

  .text .type-meta {
    font: var(--type-meta);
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

<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    Dialog,
    EmptyState,
    Icon,
    ProblemView,
    provideUiTexts,
    Spinner,
    TextField,
    tooOldToRepeat,
    unanswered,
    type UiTexts,
  } from "@stube/ui";
  import {
    clientOf,
    isDenied,
    local,
    newKey,
    problemFrom,
    type HouseholdApp,
    type PublicationState,
    type Table,
  } from "./client.ts";
  import {
    isAppId,
    isTableId,
    roleLabel,
    routeOf,
    type Target,
  } from "./model.ts";
  import TableView from "./TableView.svelte";
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    uiTexts,
  }: {
    ctx: ModuleContext;
    /** The texts of the shared components, unless they are in English. */
    uiTexts?: UiTexts | undefined;
  } = $props();
  untrack(() => {
    if (uiTexts) provideUiTexts(uiTexts);
  });
  const client = untrack(() => clientOf(ctx));
  const t = texts();

  let tables = $state.raw<Table[]>();
  let selected = $state.raw<Table>();
  let publication = $state.raw<PublicationState>({ kind: "unknown" });
  let target = $state.raw<Target>(
    untrack(() => routeOf(ctx.route.path) ?? { kind: "list" }),
  );
  let problem = $state.raw<ProblemError>();
  let loading = $state(false);
  let loadingDetail = $state(false);
  let refreshing = $state(false);
  let refreshKey = $state(0);
  let creating = $state(false);
  let name = $state("");
  let refused = $state.raw<ProblemError>();
  let failed = $state("");
  let busy = $state(false);
  let alive = true;
  let generation = 0;
  let sync = 0;
  let publicationRun = 0;
  const APPS_CHANGED = "stube:dynamic-apps-changed";

  function sameTarget(a: Target, b: Target): boolean {
    if (a.kind !== b.kind) return false;
    if (a.kind === "list" || b.kind === "list") return true;
    return a.id === b.id;
  }

  function stopped(current: number): boolean {
    return !alive || current !== generation || ctx.signal.aborted;
  }

  function notFound(): ProblemError {
    return new ProblemError(
      { type: "urn:stube:problem:not-found", title: t.list.notFound },
      new Response(null, { status: 404 }),
    );
  }

  function clear() {
    generation++;
    sync++;
    publicationRun++;
    tables = undefined;
    selected = undefined;
    publication = { kind: "unknown" };
    loading = false;
    loadingDetail = false;
    refreshing = false;
    refreshKey = 0;
    problem = undefined;
    creating = false;
    name = "";
    refused = undefined;
    failed = "";
    busy = false;
    pendingCreate = undefined;
  }

  function resetTo(next: ProblemError) {
    generation++;
    sync++;
    publicationRun++;
    tables = [];
    selected = undefined;
    publication = { kind: "unknown" };
    loading = false;
    loadingDetail = false;
    refreshing = false;
    refreshKey = 0;
    problem = next;
    creating = false;
    name = "";
    refused = undefined;
    failed = "";
    busy = false;
    pendingCreate = undefined;
    target = { kind: "list" };
    if (ctx.route.path !== "/") {
      ctx.navigate("/", { replace: true });
    }
  }

  async function refreshList(quiet = false) {
    const current = ++generation;
    if (!quiet) {
      problem = undefined;
      loading = true;
      loadingDetail = false;
    }
    try {
      const { data } = await client.GET("/api/tables/v1/tables", {
        signal: ctx.signal,
      });
      if (stopped(current)) return;
      tables = data.items;
      if (target.kind === "list") problem = undefined;
    } catch (error) {
      if (stopped(current)) return;
      const next = problemFrom(error, t.list.loadFailed);
      if (isDenied(next)) resetTo(next);
      else if (quiet && tables !== undefined)
        ctx.toast(next.title, { kind: "error" });
      else problem = next;
    } finally {
      if (alive && current === generation) loading = false;
    }
  }

  async function loadPublication(tableId: string, current: number) {
    const run = ++publicationRun;
    const live = (): boolean =>
      !stopped(current) && run === publicationRun && selected?.id === tableId;
    if (publication.kind !== "ready") publication = { kind: "unknown" };
    try {
      const { data } = await client.GET("/api/tables/v1/apps", {
        signal: ctx.signal,
      });
      if (!live()) return;
      let malformed = false;
      for (const entry of data.items) {
        if (!live()) return;
        if (!isAppId(entry.id)) {
          malformed = true;
          continue;
        }
        let app: HouseholdApp;
        try {
          const { data } = await client.GET("/api/tables/v1/apps/{id}", {
            params: { path: { id: local(entry.id) } },
            signal: ctx.signal,
          });
          app = data;
        } catch {
          if (!live()) return;
          publication = { kind: "failed" };
          return;
        }
        if (!live()) return;
        if (
          !isAppId(app.id) ||
          app.id !== entry.id ||
          !isTableId(app.table_id)
        ) {
          publication = { kind: "failed" };
          return;
        }
        if (app.table_id === tableId) {
          publication = { kind: "ready", app };
          return;
        }
      }
      publication = malformed
        ? { kind: "failed" }
        : { kind: "ready", app: null };
    } catch {
      if (!live()) return;
      publication = { kind: "failed" };
    }
  }

  async function openTarget(
    next: { kind: "table" | "app"; id: string },
    quiet = false,
  ) {
    const current = ++generation;
    publicationRun++;
    if (!quiet) {
      problem = undefined;
      selected = undefined;
      publication = { kind: "unknown" };
      loading = false;
      loadingDetail = true;
    }
    try {
      let tableId = next.id;
      let app: HouseholdApp | undefined;
      if (next.kind === "app") {
        const { data } = await client.GET("/api/tables/v1/apps/{id}", {
          params: { path: { id: local(next.id) } },
          signal: ctx.signal,
        });
        if (stopped(current)) return;
        if (
          !isAppId(data.id) ||
          data.id !== next.id ||
          !isTableId(data.table_id)
        ) {
          resetTo(notFound());
          return;
        }
        app = data;
        tableId = data.table_id;
      }
      const { data } = await client.GET("/api/tables/v1/tables/{id}", {
        params: { path: { id: local(tableId) } },
        signal: ctx.signal,
      });
      if (stopped(current)) return;
      selected = data;
      problem = undefined;
      if (quiet) refreshKey += 1;
      tables =
        tables === undefined
          ? undefined
          : tables.some((table) => table.id === data.id)
            ? tables.map((table) => (table.id === data.id ? data : table))
            : [data, ...tables];
      if (app !== undefined) publication = { kind: "ready", app };
      else if (data.role === "owner") void loadPublication(data.id, current);
      else publication = { kind: "ready", app: null };
    } catch (error) {
      if (stopped(current)) return;
      const failure = problemFrom(
        error,
        next.kind === "app" ? t.list.openAppFailed : t.list.loadOneFailed,
      );
      if (isDenied(failure)) resetTo(failure);
      else if (quiet && selected !== undefined)
        ctx.toast(failure.title, { kind: "error" });
      else problem = failure;
    } finally {
      if (alive && current === generation) loadingDetail = false;
    }
  }

  function follow(path: string) {
    const parsed = routeOf(path);
    if (parsed === undefined) {
      target = { kind: "list" };
      selected = undefined;
      publication = { kind: "unknown" };
      problem = undefined;
      loadingDetail = false;
      creating = false;
      pendingCreate = undefined;
      ctx.navigate("/", { replace: true });
      void refreshList();
      return;
    }
    if (sameTarget(parsed, target)) return;
    target = parsed;
    creating = false;
    pendingCreate = undefined;
    problem = undefined;
    if (parsed.kind === "list") {
      selected = undefined;
      publication = { kind: "unknown" };
      loadingDetail = false;
      void refreshList();
      return;
    }
    selected = undefined;
    publication = { kind: "unknown" };
    void openTarget(parsed);
  }

  function retry() {
    problem = undefined;
    if (target.kind === "list") void refreshList();
    else void openTarget(target);
  }

  async function resync() {
    if (!alive || ctx.signal.aborted) return;
    const mine = ++sync;
    refreshing = true;
    try {
      if (target.kind === "list") await refreshList(true);
      else await openTarget(target, true);
    } finally {
      if (mine === sync) refreshing = false;
    }
  }

  function select(table: Table) {
    ctx.navigate(`/table/${table.id}`);
  }

  function prepareCreate(title: string) {
    const key = newKey();
    return {
      started: Date.now(),
      title,
      send: async () => {
        const { data } = await client.POST("/api/tables/v1/tables", {
          params: { header: key },
          body: { title },
          signal: ctx.signal,
        });
        return data;
      },
    };
  }

  let pendingCreate = $state.raw<ReturnType<typeof prepareCreate>>();

  function openCreate() {
    name = "";
    refused = undefined;
    failed = "";
    busy = false;
    pendingCreate = undefined;
    creating = true;
  }

  async function create() {
    if (busy) return;
    const title = name.trim();
    if (!title) {
      failed = t.enterTableName;
      return;
    }
    if (pendingCreate && tooOldToRepeat(pendingCreate.started)) {
      pendingCreate = undefined;
      failed = t.create.tooOld;
      return;
    }
    busy = true;
    failed = "";
    refused = undefined;
    try {
      const request = pendingCreate ?? (pendingCreate = prepareCreate(title));
      const data = await request.send();
      if (!alive || ctx.signal.aborted) return;
      pendingCreate = undefined;
      tables = [
        data,
        ...(tables ?? []).filter((table) => table.id !== data.id),
      ];
      creating = false;
      ctx.navigate(`/table/${data.id}`);
    } catch (error) {
      if (!alive || ctx.signal.aborted) return;
      const next = problemFrom(error, t.create.failed);
      if (isDenied(next)) {
        pendingCreate = undefined;
        creating = false;
        resetTo(next);
        return;
      }
      if (!unanswered(error)) {
        pendingCreate = undefined;
        if (next.status === 400 || next.status === 422) {
          refused = next;
          failed = next.errors[0]?.detail ?? next.detail ?? next.title;
        } else failed = next.title;
      } else {
        failed = t.create.notConfirmed;
      }
    } finally {
      busy = false;
    }
  }

  function update(next: Table) {
    if (selected?.id === next.id) selected = next;
    if (tables !== undefined)
      tables = tables.map((table) => (table.id === next.id ? next : table));
  }

  function published(app: HouseholdApp) {
    if (selected?.id !== app.table_id) return;
    publicationRun++;
    publication = { kind: "ready", app };
    window.dispatchEvent(new Event(APPS_CHANGED));
  }

  function unpublished(app: HouseholdApp) {
    if (
      selected?.id === app.table_id ||
      (publication.kind === "ready" && publication.app?.id === app.id)
    ) {
      publicationRun++;
      publication = { kind: "ready", app: null };
    }
    if (target.kind === "app" && target.id === app.id && selected !== undefined)
      ctx.navigate(`/table/${local(selected.id)}`, { replace: true });
    window.dispatchEvent(new Event(APPS_CHANGED));
  }

  function lost(next: ProblemError) {
    resetTo(next);
  }

  onMount(() => {
    alive = true;
    ctx.signal.addEventListener("abort", clear);
    const stopRoute = ctx.onRouteChange(({ path }) => {
      follow(path);
    });
    let focused = ctx.window.focused;
    const stopFocus = ctx.window.onStateChange((win) => {
      if (win.focused && !focused) void resync();
      focused = win.focused;
    });
    const onVisibility = () => {
      if (!document.hidden) void resync();
    };
    document.addEventListener("visibilitychange", onVisibility);
    const initial = routeOf(ctx.route.path);
    if (initial === undefined) {
      target = { kind: "list" };
      ctx.navigate("/", { replace: true });
      void refreshList();
    } else {
      target = initial;
      if (initial.kind === "list") void refreshList();
      else void openTarget(initial);
    }
    return () => {
      alive = false;
      stopRoute();
      stopFocus();
      document.removeEventListener("visibilitychange", onVisibility);
      ctx.signal.removeEventListener("abort", clear);
      clear();
    };
  });
</script>

<section class="tables" aria-label={t.list.title}>
  {#if selected}
    {#key selected.id}
      <TableView
        {ctx}
        table={selected}
        {publication}
        onupdate={update}
        onpublished={published}
        onunpublished={unpublished}
        onpublicationretry={() => {
          if (selected) void loadPublication(selected.id, generation);
        }}
        onlost={lost}
        {refreshing}
        {refreshKey}
        onrefresh={() => {
          void resync();
        }}
      />
    {/key}
  {:else if loading || loadingDetail}
    <div class="center"><Spinner label={t.list.loading} /></div>
  {:else if problem}
    <ProblemView {problem} onretry={retry} />
  {:else if target.kind !== "list"}
    <div class="center"><Spinner label={t.list.loadingOne} /></div>
  {:else}
    <header class="head">
      <h1>{t.list.title}</h1>
      <div class="actions">
        <Button
          loading={refreshing}
          disabled={creating || busy}
          onclick={() => void resync()}
        >
          {t.buttons.refresh}
        </Button>
        <Button variant="primary" onclick={openCreate}>{t.list.create}</Button>
      </div>
    </header>
    {#if tables === undefined}
      <div class="center"><Spinner label={t.list.loading} /></div>
    {:else if tables.length === 0}
      <EmptyState icon="grid" title={t.list.empty} description={t.list.start} />
    {:else}
      <ul class="list" aria-label={t.list.yours}>
        {#each tables as table (table.id)}
          <li>
            <Button
              variant="quiet"
              onclick={() => {
                select(table);
              }}
            >
              <Icon name="grid" /><span class="title">{table.title}</span>
            </Button>
            <span class="role">{roleLabel(table.role)}</span>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}

  {#if creating}
    <Dialog
      bind:open={creating}
      locked={busy}
      title={t.create.title}
      description={t.create.about}
    >
      <form
        onsubmit={(event) => {
          event.preventDefault();
          void create();
        }}
      >
        <fieldset disabled={busy || pendingCreate !== undefined}>
          <TextField
            label={t.tableName}
            bind:value={name}
            maxlength={256}
            autocomplete="off"
            pointer="/title"
            problem={refused}
          />
        </fieldset>
        {#if failed}<p role="alert">{failed}</p>{/if}
      </form>
      {#snippet actions()}
        <Button disabled={busy} onclick={() => (creating = false)}>
          {t.buttons.cancel}
        </Button>
        <Button variant="primary" loading={busy} onclick={() => void create()}>
          {pendingCreate && !busy ? t.buttons.tryAgain : t.create.action}
        </Button>
      {/snippet}
    </Dialog>
  {/if}
</section>

<style>
  .tables {
    container-type: inline-size;
    box-sizing: border-box;
    min-height: 100%;
    padding: var(--space-4);
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    margin-bottom: var(--space-4);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  h1 {
    margin: 0;
    font: var(--type-title);
    letter-spacing: var(--type-title-tracking);
  }
  .center {
    display: grid;
    place-items: center;
    padding: var(--space-8);
  }
  .list {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .list li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-1) var(--space-2);
    border-bottom: 1px solid var(--line);
  }
  .list :global(button) {
    min-width: 0;
  }
  .title {
    min-width: 0;
    overflow-wrap: anywhere;
    hyphens: auto;
    text-align: start;
  }
  /* With large text, here measured in its own size, a small phone has no room for both. */
  @container (inline-size < 14em) {
    .list li {
      flex-direction: column;
      align-items: flex-start;
      gap: 0;
    }
    .role {
      /* Below the name, behind the button's inset and its icon. */
      padding: 0 0 var(--space-2)
        calc(var(--space-4) + var(--icon-md) + var(--space-2));
    }
  }
  .role {
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  form {
    display: grid;
    gap: var(--space-3);
  }
  fieldset {
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  p {
    margin: 0;
    color: var(--danger);
  }
</style>

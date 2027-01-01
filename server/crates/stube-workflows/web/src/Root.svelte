<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    MenuButton,
    ProblemView,
    provideUiTexts,
    Spinner,
    tooOldToRepeat,
    type MenuItem,
    type UiTexts,
  } from "@stube/ui";
  import {
    clientOf,
    isDenied,
    local,
    newKey,
    problemFrom,
    readChoices,
    sendDisable,
    settle,
    type DisableRequest,
    type Rule,
    type Table,
    type TaskList,
  } from "./client.ts";
  import {
    listNameOf,
    problemWords,
    routeOf,
    sameScreen,
    tableNameOf,
    validRuleId,
    type Screen,
  } from "./model.ts";
  import ChangeRule from "./ChangeRule.svelte";
  import DeleteRule from "./DeleteRule.svelte";
  import Editor from "./Editor.svelte";
  import History from "./History.svelte";
  import Pager from "./Pager.svelte";
  import TurnOn from "./TurnOn.svelte";
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    uiTexts,
  }: {
    ctx: ModuleContext;
    uiTexts?: UiTexts | undefined;
  } = $props();
  untrack(() => {
    if (uiTexts) provideUiTexts(uiTexts);
  });
  const client = untrack(() => clientOf(ctx));
  const t = texts();
  interface Off {
    id: string;
    busy: boolean;
    pending?: DisableRequest;
    failed: string;
  }
  let route = $state.raw<Screen>(
    untrack(() => routeOf(ctx.route.path) ?? { name: "list" }),
  );
  let returning = false;
  let heading = $state<HTMLElement>();
  let page = $state<HTMLElement>();
  let newButton = $state<HTMLElement>();
  let rules = $state.raw<Rule[]>();
  let nextCursor = $state.raw<string | null>(null);
  let tables = $state.raw<Table[]>([]);
  let lists = $state.raw<TaskList[]>([]);
  let loading = $state(true);
  let loadingMore = $state(false);
  let moreFailed = $state("");
  let problem = $state.raw<ProblemError>();
  let notice = $state("");
  let turningOn = $state.raw<Rule>();
  let changing = $state.raw<Rule>();
  let deleting = $state.raw<Rule>();
  let changeBusy = $state(false);
  let editReread = false;
  let editRule = $state.raw<Rule>();
  let editProblem = $state.raw<ProblemError>();
  let refreshSignal = $state(0);
  let off = $state.raw<Off>();
  let alive = false;
  let listRun = 0;
  let offRun = 0;
  let editRun = 0;
  let pagesLoaded = 0;
  let focusRuleId = "";

  const still = () => alive && !ctx.signal.aborted;

  function clearAll() {
    listRun++;
    offRun++;
    editRun++;
    rules = undefined;
    nextCursor = null;
    tables = [];
    lists = [];
    loading = false;
    loadingMore = false;
    moreFailed = "";
    problem = undefined;
    notice = "";
    turningOn = undefined;
    off = undefined;
    changing = deleting = undefined;
    changeBusy = editReread = false;
    editRule = editProblem = undefined;
    pagesLoaded = 0;
  }

  function deny(next: ProblemError) {
    clearAll();
    rules = [];
    problem = next;
  }

  async function loadList(quiet = false) {
    const run = ++listRun;
    loadingMore = false;
    if (!quiet) {
      loading = true;
      problem = undefined;
    }
    const rulesWork = (async () => {
      const items: Rule[] = [];
      let cursor: string | undefined;
      let next: string | null = null;
      let read = 0;
      while (read < Math.max(1, pagesLoaded)) {
        const { data } = await client.GET("/api/workflows/v1/rules", {
          params: { query: { limit: 50, ...(cursor ? { cursor } : {}) } },
          signal: ctx.signal,
        });
        items.push(...data.items);
        read++;
        next = data.next_cursor;
        if (next === null) break;
        cursor = next;
      }
      return { items, next, read };
    })();
    const [rulesResult, choices] = await Promise.all([
      settle(rulesWork, t.list.loadFailed),
      readChoices(client, ctx.signal, t.list.loadFailed),
    ]);
    if (!still() || run !== listRun) return;
    if (!rulesResult.ok) {
      const next = rulesResult.problem;
      if (isDenied(next)) deny(next);
      else if (quiet && rules !== undefined)
        ctx.toast(problemWords(next, t), { kind: "error" });
      else {
        problem = next;
        loading = false;
      }
      return;
    }
    rules = rulesResult.value.items;
    nextCursor = rulesResult.value.next;
    pagesLoaded = rulesResult.value.read;
    problem = undefined;
    loading = false;
    if (choices.tables.ok) tables = choices.tables.value;
    else if (choices.tables.problem.status === 401) {
      deny(choices.tables.problem);
      return;
    } else tables = [];
    if (choices.lists.ok) lists = choices.lists.value;
    else if (choices.lists.problem.status === 401) {
      deny(choices.lists.problem);
      return;
    } else lists = [];
    const fresh = (id: string) => (rules ?? []).find((one) => one.id === id);
    if (changing && !fresh(changing.id)?.available) {
      changing = undefined;
      changeBusy = editReread = false;
      notice = t.list.stopped;
    }
    if (
      deleting &&
      (!fresh(deleting.id) ||
        (!fresh(deleting.id)?.available && deleting.available))
    ) {
      deleting = undefined;
      notice = t.list.stopped;
    }
    if (focusRuleId !== "") focusRuleMenu();
  }

  function focusRuleMenu() {
    const id = focusRuleId;
    if (!id || route.name !== "list" || rules === undefined) return;
    focusRuleId = "";
    void tick().then(() => {
      if (!still() || route.name !== "list") return;
      const menu = page?.querySelector<HTMLElement>(
        `[data-rule-menu="${id}"] button`,
      );
      if (menu) menu.focus();
      else heading?.focus();
    });
  }

  async function moreRules() {
    if (nextCursor === null || loadingMore) return;
    const run = listRun;
    const cursor = nextCursor;
    loadingMore = true;
    moreFailed = "";
    try {
      const { data } = await client.GET("/api/workflows/v1/rules", {
        params: { query: { limit: 50, cursor } },
        signal: ctx.signal,
      });
      if (!still() || run !== listRun) return;
      const known = new Set((rules ?? []).map((one) => one.id));
      rules = [
        ...(rules ?? []),
        ...data.items.filter((one) => !known.has(one.id)),
      ];
      nextCursor = data.next_cursor;
      pagesLoaded++;
    } catch (error) {
      if (!still() || run !== listRun) return;
      const next = problemFrom(error, t.list.moreFailed);
      if (isDenied(next)) deny(next);
      else moreFailed = problemWords(next, t);
    } finally {
      if (still() && run === listRun) loadingMore = false;
    }
  }

  function reread() {
    if (!still()) return;
    if (route.name === "edit" && changeBusy) {
      editReread = true;
      return;
    }
    refreshSignal++;
    if (route.name === "list") void loadList(true);
    else if (route.name === "edit") void loadEdit(route.id, true);
  }

  function follow(path: string) {
    const next = routeOf(path);
    if (next === undefined) {
      route = { name: "list" };
      ctx.navigate("/", { replace: true });
      void loadList(false);
      return;
    }
    if (sameScreen(next, route)) return;
    route = next;
    changing = deleting = undefined;
    changeBusy = editReread = false;
    turningOn = undefined;
    if (next.name !== "list") notice = "";
    if (next.name === "list") {
      void loadList(false);
      void tick().then(() => {
        if (!alive || route.name !== "list") return;
        if (focusRuleId !== "") focusRuleMenu();
        else if (returning) {
          returning = false;
          newButton?.querySelector<HTMLElement>("button")?.focus();
        } else heading?.focus();
      });
    } else if (next.name === "edit") {
      editRule = undefined;
      editProblem = undefined;
      void loadEdit(next.id, false);
    } else {
      editRule = undefined;
      editProblem = undefined;
    }
  }

  function backFromHistory() {
    focusRuleId = route.name === "history" ? route.id : "";
    returning = false;
    ctx.navigate("/", { replace: true });
  }

  function closeEditor() {
    returning = true;
    ctx.navigate("/", { replace: true });
  }

  function finishedEditor(message: string) {
    notice = message;
    closeEditor();
  }

  function stopEdit() {
    changing = deleting = undefined;
    changeBusy = editReread = false;
    editRun++;
    editRule = editProblem = undefined;
    notice = t.list.stopped;
    returning = false;
    if (route.name === "edit" || route.name === "history")
      ctx.navigate("/", { replace: true });
    else {
      route = { name: "list" };
      void loadList(false);
    }
  }

  async function loadEdit(id: string, quiet: boolean) {
    if (!validRuleId(id)) {
      stopEdit();
      return;
    }
    const run = ++editRun;
    if (!quiet) {
      editProblem = undefined;
    }
    try {
      const { data } = await client.GET("/api/workflows/v1/rules/{id}", {
        params: { path: { id } },
        signal: ctx.signal,
      });
      if (!still() || run !== editRun) return;
      if (!data.available) {
        stopEdit();
        return;
      }
      if (quiet && editRule !== undefined) {
        return;
      }
      if (data.enabled) {
        editRule = undefined;
        if (quiet && changing !== undefined) return;
        changing = data;
        return;
      }
      changing = undefined;
      editRule = data;
      editProblem = undefined;
    } catch (error) {
      if (!still() || run !== editRun) return;
      const next = problemFrom(error, t.list.loadFailed);
      if (isDenied(next)) {
        stopEdit();
        return;
      }
      if (quiet && editRule !== undefined) {
        ctx.toast(problemWords(next, t), { kind: "error" });
        return;
      }
      editProblem = next;
    }
  }

  function updateRule(next: Rule) {
    if (rules !== undefined)
      rules = rules.map((one) => (one.id === next.id ? next : one));
  }

  function finishTurnOn(result: {
    next?: Rule;
    notice: string;
    reload?: boolean;
  }) {
    turningOn = undefined;
    notice = result.notice;
    if (result.next) updateRule(result.next);
    if (result.reload) void loadList(true);
  }

  function closeTurnOn() {
    turningOn = undefined;
    void loadList(true);
  }

  async function turnOff(rule: Rule) {
    if (off?.busy) return;
    const pending = off?.id === rule.id ? off.pending : undefined;
    if (pending && tooOldToRepeat(pending.started)) {
      off = undefined;
      notice = t.list.tooOld;
      void loadList(true);
      return;
    }
    const request = pending ?? {
      key: newKey(),
      ruleId: rule.id,
      revision: rule.revision,
      started: Date.now(),
    };
    const run = ++offRun;
    off = { id: rule.id, busy: true, pending: request, failed: "" };
    const result = await sendDisable(
      client,
      request,
      ctx.signal,
      t.list.loadFailed,
    );
    if (!still() || run !== offRun || result.kind === "late") return;
    if (result.kind === "ok") {
      off = undefined;
      updateRule(result.rule);
      notice = t.list.turnedOff;
    } else if (result.kind === "conflict") {
      off = undefined;
      notice = t.list.changed;
      void loadList(true);
    } else if (result.kind === "unanswered") {
      off = {
        id: rule.id,
        busy: false,
        pending: request,
        failed: t.list.notConfirmed,
      };
    } else {
      off = {
        id: rule.id,
        busy: false,
        failed: problemWords(result.problem, t),
      };
      if (result.kind === "denied") void loadList(true);
    }
  }

  function startChange(rule: Rule) {
    if (!rule.available) return;
    if (!rule.enabled) {
      ctx.navigate(`/rule/${local(rule.id)}/edit`);
      return;
    }
    changing = rule;
  }
  function changeBusyChanged(busy: boolean) {
    changeBusy = busy;
    if (busy || !editReread) return;
    editReread = false;
    if (!still()) return;
    if (route.name === "edit") {
      refreshSignal++;
      void loadEdit(route.id, true);
    } else if (route.name === "list") void loadList(true);
  }

  function finishChange(text: string, next?: Rule) {
    const edit = route.name === "edit";
    changing = undefined;
    changeBusy = false;
    if (!next) {
      notice = text;
      if (edit) ctx.navigate("/", { replace: true });
      else void loadList(true);
      return;
    }
    updateRule(next);
    if (edit) {
      editRule = next;
      editProblem = undefined;
    } else ctx.navigate(`/rule/${local(next.id)}/edit`);
  }

  function finishDelete(text: string, ruleId?: string) {
    deleting = undefined;
    if (ruleId === undefined) {
      notice = text;
      void loadList(true);
      return;
    }
    const current = rules ?? [];
    const index = current.findIndex((one) => one.id === ruleId);
    const next = index >= 0 ? current[index + 1] : undefined;
    notice = t.list.deleted;
    if (index >= 0) rules = current.filter((one) => one.id !== ruleId);
    void loadList(true);
    void tick().then(() => {
      if (!alive || route.name !== "list") return;
      (next
        ? page?.querySelector<HTMLElement>(
            `[data-rule-menu="${local(next.id)}"] button`,
          )
        : newButton?.querySelector<HTMLElement>("button")
      )?.focus();
    });
  }

  const ruleMenu = (rule: Rule): MenuItem[] => [
    {
      id: "change",
      label: t.list.change,
      disabled: !rule.available,
      onselect: () => {
        startChange(rule);
      },
    },
    {
      id: "history",
      label: t.list.history,
      onselect: () => {
        ctx.navigate(`/rule/${local(rule.id)}/history`);
      },
    },
    {
      id: "delete",
      label: t.list.delete,
      danger: true,
      onselect: () => {
        deleting = rule;
      },
    },
  ];

  onMount(() => {
    alive = true;
    const stopRoute = ctx.onRouteChange(({ path }) => {
      follow(path);
    });
    ctx.signal.addEventListener("abort", () => {
      alive = false;
      clearAll();
    });
    let focused = ctx.window.focused;
    const stopFocus = ctx.window.onStateChange((win) => {
      if (win.focused && !focused) reread();
      focused = win.focused;
    });
    const onVisibility = () => {
      if (!document.hidden) reread();
    };
    document.addEventListener("visibilitychange", onVisibility);
    let stopEvents: (() => void) | undefined;
    try {
      stopEvents = ctx.events.subscribe([], (event) => {
        if (event.kind === "reset") reread();
      });
    } catch {
      stopEvents = undefined;
    }
    const initial = routeOf(ctx.route.path);
    if (initial === undefined) {
      route = { name: "list" };
      ctx.navigate("/", { replace: true });
      void loadList(false);
    } else {
      route = initial;
      if (initial.name === "list") void loadList(false);
      else if (initial.name === "edit") void loadEdit(initial.id, false);
    }
    if (route.name === "list")
      void tick().then(() => {
        if (alive && route.name === "list") heading?.focus();
      });
    return () => {
      alive = false;
      stopRoute();
      stopFocus();
      stopEvents?.();
      document.removeEventListener("visibilitychange", onVisibility);
      clearAll();
    };
  });
</script>

{#if route.name === "new"}
  <Editor
    {ctx}
    {refreshSignal}
    onfinished={finishedEditor}
    onclose={closeEditor}
    onstopped={stopEdit}
  />
{:else if route.name === "edit"}
  {#if editRule}
    <Editor
      {ctx}
      {refreshSignal}
      rule={editRule}
      onfinished={finishedEditor}
      onclose={closeEditor}
      onstopped={stopEdit}
    />
  {:else if editProblem}
    <ProblemView
      problem={editProblem}
      onretry={() => route.name === "edit" && void loadEdit(route.id, false)}
    />
  {:else}
    <div class="center"><Spinner label={t.editor.loading} /></div>
  {/if}
{:else if route.name === "history"}
  <History
    {ctx}
    ruleId={route.id}
    onback={backFromHistory}
    onstopped={stopEdit}
  />
{:else}
  <section class="page" aria-label={t.list.title} bind:this={page}>
    <header class="head">
      <h1 bind:this={heading} tabindex="-1">{t.list.title}</h1>
      <span class="new" bind:this={newButton}>
        <Button
          variant="primary"
          onclick={() => {
            ctx.navigate("/new");
          }}
        >
          {t.list.new}
        </Button>
      </span>
    </header>
    <p
      class={["live", { shown: notice !== "" }]}
      role="status"
      aria-live="polite"
    >
      {notice}
    </p>
    {#if loading && rules === undefined}
      <div class="center"><Spinner label={t.list.loading} /></div>
    {:else if problem}
      <ProblemView {problem} onretry={() => void loadList(false)} />
    {:else if rules?.length === 0}
      <EmptyState icon="play" title={t.list.empty} description={t.list.start} />
    {:else if rules}
      <ul class="rules" aria-label={t.list.yours}>
        {#each rules as rule (rule.id)}
          <li class="rule">
            <div class="rule-text">
              {#if rule.available}
                <span class="label">{rule.label ?? t.list.unnamed}</span>
                <span class="meta">
                  {t.list.tableAndList(
                    tableNameOf(rule, tables, t),
                    listNameOf(rule, lists, t),
                  )}
                </span>
              {:else}
                <span class="meta">{t.list.stopped}</span>
              {/if}
            </div>
            <div class="rule-side">
              <span class="state">{rule.enabled ? t.list.on : t.list.off}</span>
              {#if rule.enabled}
                <Button
                  loading={off?.id === rule.id && off.busy}
                  onclick={() => void turnOff(rule)}
                >
                  {off?.id === rule.id && off.pending && !off.busy
                    ? t.buttons.tryAgain
                    : t.list.turnOff}
                </Button>
              {:else if rule.available}
                <Button
                  onclick={() => {
                    turningOn = rule;
                  }}
                >
                  {t.list.turnOn}
                </Button>
              {/if}
              <span data-rule-menu={local(rule.id)}>
                <MenuButton
                  label={t.list.moreActions(
                    rule.available
                      ? (rule.label ?? t.list.unnamed)
                      : t.list.unnamed,
                  )}
                  icon="more"
                  variant="quiet"
                  items={ruleMenu(rule)}
                />
              </span>
            </div>
            {#if off?.id === rule.id && off.failed}<p role="alert">
                {off.failed}
              </p>{/if}
          </li>
        {/each}
      </ul>
      <Pager
        {moreFailed}
        moreLabel={t.list.more}
        retryLabel={t.buttons.tryAgain}
        {loadingMore}
        hasMore={nextCursor !== null}
        onmore={() => void moreRules()}
      />
    {/if}
  </section>
{/if}

{#if turningOn}
  <TurnOn
    {ctx}
    rule={turningOn}
    {refreshSignal}
    onclose={closeTurnOn}
    ondone={finishTurnOn}
  />
{/if}

{#if changing}
  <ChangeRule
    {ctx}
    rule={changing}
    onclose={() => {
      if (!changing) return;
      changing = undefined;
      changeBusy = editReread = false;
      if (route.name === "edit") ctx.navigate("/", { replace: true });
      else void loadList(true);
    }}
    ondone={finishChange}
    onbusy={changeBusyChanged}
  />
{/if}

{#if deleting}
  <DeleteRule
    {ctx}
    rule={deleting}
    listName={listNameOf(deleting, lists, t)}
    onclose={() => {
      if (!deleting) return;
      deleting = undefined;
      void loadList(true);
    }}
    ondone={finishDelete}
  />
{/if}

<style>
  .page,
  .rules {
    box-sizing: border-box;
  }
  .page {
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
  h1 {
    margin: 0;
    font: var(--type-title);
    letter-spacing: var(--type-title-tracking);
    overflow-wrap: anywhere;
  }
  h1:focus {
    outline: none;
  }
  .center {
    display: grid;
    place-items: center;
    padding: var(--space-8);
  }
  .live {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
    margin: 0;
  }
  .live.shown {
    position: static;
    width: auto;
    height: auto;
    overflow: visible;
    clip-path: none;
    white-space: normal;
    margin: 0 0 var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    background: var(--info-soft);
    color: var(--ink);
    overflow-wrap: anywhere;
  }
  .rules {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .rule {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-2);
    border-bottom: 1px solid var(--line);
  }
  .rule-text {
    display: grid;
    gap: var(--space-1);
    min-width: 0;
    flex: 1 1 12rem;
  }
  :global(.dialog-copy .label),
  .label {
    font: var(--type-body-strong);
    letter-spacing: var(--type-body-strong-tracking);
    overflow-wrap: anywhere;
  }
  :global(.dialog-copy .meta),
  .meta,
  .state {
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    overflow-wrap: anywhere;
  }
  .rule-side {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  p[role="alert"] {
    flex-basis: 100%;
    margin: 0;
    color: var(--danger);
    overflow-wrap: anywhere;
  }
  :global(.dialog-copy) {
    display: grid;
    gap: var(--space-2);
  }
  :global(.dialog-copy p) {
    margin: 0;
    overflow-wrap: anywhere;
  }
  :global(.dialog-copy [role="alert"]) {
    color: var(--danger);
  }
</style>

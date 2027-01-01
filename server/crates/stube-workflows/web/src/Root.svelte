<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    ProblemView,
    provideUiTexts,
    Spinner,
    tooOldToRepeat,
    unanswered,
    type UiTexts,
  } from "@stube/ui";
  import {
    clientOf,
    ifMatch,
    isConflict,
    isDenied,
    local,
    newKey,
    problemFrom,
    readChoices,
    settle,
    type Key,
    type Rule,
    type Table,
    type TaskList,
  } from "./client.ts";
  import { problemWords, routeOf, type Screen } from "./model.ts";
  import Editor from "./Editor.svelte";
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
  interface Pending {
    key: Key;
    ruleId: string;
    revision: number;
    started: number;
  }
  interface Off {
    id: string;
    busy: boolean;
    pending?: Pending;
    failed: string;
  }
  let route = $state.raw<Screen>(
    untrack(() => routeOf(ctx.route.path) ?? "list"),
  );
  let returning = false;
  let heading = $state<HTMLElement>();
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
  let refreshSignal = $state(0);
  let off = $state.raw<Off>();
  let alive = false;
  let listRun = 0;
  let offRun = 0;
  let pagesLoaded = 0;

  const still = () => alive && !ctx.signal.aborted;

  function clearAll() {
    listRun++;
    offRun++;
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
    refreshSignal++;
    if (route === "list") void loadList(true);
  }

  function follow(path: string) {
    const next = routeOf(path);
    if (next === undefined) {
      route = "list";
      ctx.navigate("/", { replace: true });
      void loadList(false);
      return;
    }
    if (next === route) return;
    route = next;
    if (next === "editor") {
      turningOn = undefined;
      notice = "";
      return;
    }
    void loadList(false);
    void tick().then(() => {
      if (!alive || route !== "list") return;
      if (returning) {
        returning = false;
        newButton?.querySelector<HTMLElement>("button")?.focus();
      } else heading?.focus();
    });
  }

  function closeEditor() {
    returning = true;
    ctx.navigate("/", { replace: true });
  }

  function finishedEditor(message: string) {
    notice = message;
    closeEditor();
  }

  function updateRule(next: Rule) {
    if (rules !== undefined)
      rules = rules.map((one) => (one.id === next.id ? next : one));
  }

  const tableNameOf = (rule: Rule) => {
    const id = rule.collection_id ? local(rule.collection_id) : "";
    return tables.find((one) => one.id === id)?.title ?? t.list.unknownTable;
  };
  const listNameOf = (rule: Rule) => {
    const id = rule.list_id ? local(rule.list_id) : "";
    return lists.find((one) => one.id === id)?.name ?? t.list.unknownList;
  };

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
    try {
      const { data } = await client.POST(
        "/api/workflows/v1/rules/{id}/disable",
        {
          params: {
            path: { id: local(request.ruleId) },
            header: { ...request.key, "If-Match": ifMatch(request.revision) },
          },
          signal: ctx.signal,
        },
      );
      if (!still() || run !== offRun) return;
      off = undefined;
      updateRule(data);
      notice = t.list.turnedOff;
    } catch (error) {
      if (!still() || run !== offRun) return;
      const next = problemFrom(error, t.list.loadFailed);
      if (isConflict(next)) {
        off = undefined;
        notice = t.list.changed;
        void loadList(true);
      } else if (unanswered(error)) {
        off = {
          id: rule.id,
          busy: false,
          pending: request,
          failed: t.list.notConfirmed,
        };
      } else {
        off = { id: rule.id, busy: false, failed: problemWords(next, t) };
        if (isDenied(next)) void loadList(true);
      }
    } finally {
      if (still() && run === offRun && off?.id === rule.id && off.busy)
        off = { ...off, busy: false };
    }
  }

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
      route = "list";
      ctx.navigate("/", { replace: true });
      void loadList(false);
    } else {
      route = initial;
      if (initial === "list") void loadList(false);
    }
    if (route === "list")
      void tick().then(() => {
        if (alive && route === "list") heading?.focus();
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

{#if route === "editor"}
  <Editor
    {ctx}
    {refreshSignal}
    onfinished={finishedEditor}
    onclose={closeEditor}
  />
{:else}
  <section class="page" aria-label={t.list.title}>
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
      class="live"
      class:shown={notice !== ""}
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
                  {t.list.tableAndList(tableNameOf(rule), listNameOf(rule))}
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
            </div>
            {#if off?.id === rule.id && off.failed}<p role="alert">
                {off.failed}
              </p>{/if}
          </li>
        {/each}
      </ul>
      {#if moreFailed}<p role="alert">{moreFailed}</p>{/if}
      {#if nextCursor !== null}
        <div class="more">
          <Button
            loading={loadingMore}
            disabled={loading || loadingMore}
            onclick={() => void moreRules()}
          >
            {moreFailed ? t.buttons.tryAgain : t.list.more}
          </Button>
        </div>
      {/if}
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
  .label {
    font: var(--type-body-strong);
    letter-spacing: var(--type-body-strong-tracking);
    overflow-wrap: anywhere;
  }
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
  .more {
    display: flex;
    justify-content: center;
    padding: var(--space-3);
  }
  p[role="alert"] {
    flex-basis: 100%;
    margin: 0;
    color: var(--danger);
    overflow-wrap: anywhere;
  }
</style>

<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    Icon,
    ProblemView,
    Spinner,
    tooOldToRepeat,
  } from "@stube/ui";
  import {
    clientOf,
    isDenied,
    local,
    newKey,
    readChoices,
    sendRetry,
    settle,
    type RetryRequest,
    type Rule,
    type Run,
    type Table,
    type TaskList,
  } from "./client.ts";
  import {
    badRun,
    listNameOf,
    liveRun,
    mergeRuns,
    problemWords as words,
    retryable,
    runExtra,
    runWords,
    stoppedRuns,
    tableNameOf,
    timeFormatter,
    validRuleId,
  } from "./model.ts";
  import Pager from "./Pager.svelte";
  import { texts } from "./texts/index.ts";

  type Kind = "open" | "refresh" | "follow" | "more";
  interface Props {
    ctx: ModuleContext;
    ruleId: string;
    onback: () => void;
    onstopped: () => void;
  }
  let { ctx, ruleId, onback, onstopped }: Props = $props();
  const client = untrack(() => clientOf(ctx));
  const t = texts();
  const h = t.history;
  const lf = h.loadFailed;
  const { locale, timeZone } = untrack(() => ctx.session);
  let rule = $state.raw<Rule>();
  let tables = $state.raw<Table[]>([]);
  let lists = $state.raw<TaskList[]>([]);
  let runs = $state.raw<Run[]>();
  let cursor = $state.raw<string | null>(null);
  let loading = $state(true);
  let moreBusy = $state(false);
  let moreMsg = $state("");
  let problem = $state.raw<ProblemError>();
  let notice = $state("");
  let msg = $state("");
  let busy = $state<string>();
  let sent = $state.raw<Record<string, RetryRequest>>({});
  let timedOut = $state(false);
  let failed = $state(false);
  let page = $state<HTMLElement>();
  let alive = false;
  let epoch = 0;
  let pageCount = 0;
  let moreQueued = false;
  let current: { kind: Kind; controller: AbortController } | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let endAt: number | undefined;
  let tellId = "";
  const still = () => alive && !ctx.signal.aborted;
  const gone = (mine: number, signal: AbortSignal) =>
    !still() || mine !== epoch || signal.aborted;
  const hasLive = $derived(runs?.some(liveRun) ?? false);
  const anyRetry = $derived(runs?.some(retryable) ?? false);
  const when = timeFormatter(locale, timeZone);
  const ask = <T,>(work: Promise<T>) => settle(work, lf);
  const rawPage = (signal: AbortSignal, cursor?: string) =>
    client
      .GET("/api/workflows/v1/rules/{id}/runs", {
        params: {
          path: { id: ruleId },
          query: { limit: 50, ...(cursor ? { cursor } : {}) },
        },
        signal,
      })
      .then(({ data }) => data);
  const getRule = (signal: AbortSignal) =>
    ask(
      client.GET("/api/workflows/v1/rules/{id}", {
        params: { path: { id: ruleId } },
        signal,
      }),
    );
  const getRun = (id: string, signal: AbortSignal) =>
    ask(
      client.GET("/api/workflows/v1/runs/{id}", {
        params: { path: { id: local(id) } },
        signal,
      }),
    );
  function stopTimer() {
    clearTimeout(timer);
    timer = undefined;
  }
  function resetFollow() {
    timedOut = failed = false;
    endAt = Date.now() + 30000;
    stopTimer();
  }
  function planFollow() {
    stopTimer();
    if (!still() || document.hidden || timedOut) return;
    if (!hasLive) {
      timedOut = failed = false;
      endAt = undefined;
      return;
    }
    endAt ??= Date.now() + 30000;
    if (Date.now() >= endAt) {
      timedOut = true;
      return;
    }
    timer = setTimeout(() => {
      timer = undefined;
      if (!still() || document.hidden || timedOut) return;
      if (!(runs ?? []).some(liveRun)) planFollow();
      else if (Date.now() >= (endAt ?? 0)) timedOut = true;
      else void read("follow");
    }, 2000);
  }
  function clear() {
    epoch++;
    moreQueued = false;
    current?.controller.abort();
    current = undefined;
    stopTimer();
    endAt = undefined;
    timedOut = failed = false;
    rule = runs = undefined;
    tables = lists = [];
    cursor = null;
    loading = moreBusy = false;
    moreMsg = notice = msg = "";
    problem = busy = undefined;
    sent = {};
    pageCount = 0;
    tellId = "";
  }
  function deny(next: ProblemError): true {
    clear();
    problem = next;
    return true;
  }
  function blocked(next: ProblemError): boolean {
    if (next.status === 401) return deny(next);
    if (!isDenied(next)) return false;
    onstopped();
    return true;
  }
  function stopAll(fresh: Run[] = []): true {
    runs = stoppedRuns(mergeRuns(runs, fresh, true));
    tellId = "";
    notice = "";
    msg = "";
    moreMsg = "";
    return true;
  }
  function report(next: ProblemError): true {
    if (blocked(next)) return true;
    if (runs === undefined) {
      loading = false;
      problem = next;
    } else ctx.toast(words(next, t), { kind: "error" });
    return true;
  }
  function outcome(list: Run[]) {
    const found = list.find((one) => one.id === tellId);
    if (!found?.available) {
      if (found) tellId = "";
      return;
    }
    if (liveRun(found)) return;
    notice = runWords(found, t);
    tellId = "";
  }
  async function readPages(count: number, signal: AbortSignal) {
    let next: string | undefined;
    const items: Run[] = [];
    for (let read = 1; ; read++) {
      const data = await rawPage(signal, next);
      items.push(...data.items);
      if (data.next_cursor === null || read >= Math.max(1, count))
        return { items, next: data.next_cursor, read };
      next = data.next_cursor;
    }
  }
  async function readList(open: boolean, signal: AbortSignal, mine: number) {
    if (open) loading = true;
    if (open) problem = undefined;
    const [r, c, p] = await Promise.all([
      getRule(signal),
      readChoices(client, signal, lf),
      ask(readPages(open ? 1 : Math.max(1, pageCount), signal)),
    ]);
    if (gone(mine, signal)) return;
    if (!r.ok) return report(r.problem);
    for (const one of [c.tables, c.lists])
      if (!one.ok && one.problem.status === 401) return deny(one.problem);
    tables = c.tables.ok ? c.tables.value : [];
    lists = c.lists.ok ? c.lists.value : [];
    if (!p.ok) return report(p.problem);
    rule = r.value.data;
    pageCount = p.value.read;
    cursor = p.value.next;
    loading = false;
    problem = undefined;
    if (!rule.available) return stopAll(p.value.items);
    runs = mergeRuns(undefined, p.value.items, true);
    outcome(runs);
    failed = false;
    return;
  }
  async function readMore(signal: AbortSignal, mine: number) {
    if (cursor === null) return;
    const answer = await settle(rawPage(signal, cursor), h.moreFailed);
    if (gone(mine, signal)) return;
    if (!answer.ok) {
      if (!blocked(answer.problem)) moreMsg = words(answer.problem, t);
      return;
    }
    runs = mergeRuns(runs, answer.value.items, false);
    cursor = answer.value.next_cursor;
    pageCount++;
    return;
  }
  async function readFollow(signal: AbortSignal, mine: number) {
    const [r, p] = await Promise.all([getRule(signal), ask(rawPage(signal))]);
    if (gone(mine, signal)) return;
    if (!r.ok || !p.ok) {
      const next = !r.ok ? r.problem : !p.ok ? p.problem : undefined;
      if (next && !blocked(next)) failed = true;
      return;
    }
    rule = r.value.data;
    const first = p.value.items;
    if (!rule.available) return stopAll(first);
    runs = mergeRuns(runs, first, true);
    outcome(runs);
    const firstIds = first.map((one) => one.id);
    let detailFailed = false;
    for (const one of runs) {
      if (!liveRun(one) || firstIds.includes(one.id)) continue;
      if (gone(mine, signal)) return;
      const answer = await getRun(one.id, signal);
      if (gone(mine, signal)) return;
      if (!answer.ok) {
        if (blocked(answer.problem)) return;
        detailFailed = true;
      } else runs = mergeRuns(runs, [answer.value.data], true);
    }
    failed = detailFailed;
    outcome(runs);
    return;
  }
  async function read(kind: Kind) {
    if (!still()) return;
    if (current) {
      if (kind === "follow") return;
      if (kind === "more") return void (moreQueued = true);
      if (kind !== "refresh") return;
      if (current.kind === "more") moreQueued = true;
      epoch++;
      current.controller.abort();
      current = undefined;
    }
    const controller = new AbortController();
    current = { kind, controller };
    const active = () => current?.controller === controller;
    const join = controller.abort.bind(controller);
    ctx.signal.addEventListener("abort", join);
    const mine = epoch;
    const signal = controller.signal;
    try {
      if (kind === "more") await readMore(signal, mine);
      else if (kind === "follow") await readFollow(signal, mine);
      else await readList(kind === "open", signal, mine);
    } finally {
      ctx.signal.removeEventListener("abort", join);
      if (active()) {
        current = undefined;
        if (kind === "more") moreBusy = false;
        if (still()) {
          if (moreQueued) {
            moreQueued = false;
            moreBusy = true;
            void read("more");
          } else planFollow();
        }
      }
    }
  }
  function moreRuns() {
    if (cursor === null || moreBusy || !still()) return;
    moreBusy = true;
    moreMsg = "";
    void read("more");
  }
  async function focus(id: string) {
    await tick();
    page?.querySelector<HTMLElement>(`[data-run="${local(id)}"]`)?.focus();
  }
  async function reread(id: string) {
    const mine = epoch;
    const answer = await getRun(id, ctx.signal);
    if (!still() || mine !== epoch) return;
    if (!answer.ok) {
      if (!blocked(answer.problem)) msg = words(answer.problem, t);
      return;
    }
    runs = mergeRuns(runs, [answer.value.data], true);
    if (answer.value.data.can_retry !== true) void focus(id);
  }
  function dropPending(x: string) {
    if (x in sent)
      sent = Object.fromEntries(Object.entries(sent).filter(([k]) => k !== x));
  }
  async function retryRun(run: Run) {
    if (busy !== undefined || !still() || !retryable(run)) return;
    const kept = sent[run.id];
    if (kept && tooOldToRepeat(kept.started)) {
      dropPending(run.id);
      notice = h.tooOld;
      msg = "";
      void read("refresh");
      return;
    }
    const req = kept ?? { key: newKey(), runId: run.id, started: Date.now() };
    sent = { ...sent, [run.id]: req };
    busy = run.id;
    msg = "";
    const a = await sendRetry(client, req, ctx.signal, lf);
    if (!still() || a.kind === "late") return;
    if (a.kind !== "unanswered") epoch++;
    busy = undefined;
    if (a.kind === "unanswered") return void (msg = h.unknown);
    dropPending(run.id);
    if (a.kind === "ok") {
      if (rule !== undefined && !rule.available) return;
      runs = mergeRuns(runs, [a.run], true);
      const live = liveRun(a.run);
      notice = live ? h.trying : runWords(a.run, t);
      tellId = live ? a.run.id : "";
      if (live) void focus(a.run.id);
      resetFollow();
      planFollow();
    } else if (
      a.kind === "conflict" ||
      (a.kind === "denied" && a.problem.status === 403)
    ) {
      msg = a.kind === "conflict" ? h.noLonger : h.accessEnded;
      await reread(run.id);
    } else if (a.kind === "denied" && a.problem.status === 401) deny(a.problem);
    else if (a.kind === "denied" && a.problem.status === 404) onstopped();
    else msg = words(a.problem, t);
  }
  function refresh(restart: unknown = false) {
    if (!still()) return;
    if (restart) resetFollow();
    void read("refresh");
  }
  onMount(() => {
    if (!validRuleId(ruleId)) {
      onstopped();
      return;
    }
    alive = true;
    ctx.signal.addEventListener("abort", clear);
    let focused = ctx.window.focused;
    const stopFocus = ctx.window.onStateChange((win) => {
      if (win.focused && !focused) refresh();
      focused = win.focused;
    });
    const stopEvents = (() => {
      try {
        return ctx.events.subscribe([], (event) => {
          if (event.kind === "reset" && still()) refresh();
        });
      } catch {
        return undefined;
      }
    })();
    const onVisibility = () => {
      if (!document.hidden) {
        resetFollow();
        refresh();
      } else stopTimer();
    };
    document.addEventListener("visibilitychange", onVisibility);
    void read("open");
    void tick().then(() => {
      if (alive) page?.querySelector<HTMLElement>("h1")?.focus();
    });
    return () => {
      alive = false;
      stopTimer();
      stopFocus();
      stopEvents?.();
      ctx.signal.removeEventListener("abort", clear);
      document.removeEventListener("visibilitychange", onVisibility);
      clear();
    };
  });
</script>

<section class="page" aria-label={h.title} bind:this={page}>
  <header class="head">
    <div class="head-row">
      <Button variant="quiet" onclick={onback}>{h.back}</Button>
      <h1 tabindex="-1">{h.title}</h1>
    </div>
    {#if rule}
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
    {/if}
  </header>
  <p
    class={["live", { shown: notice !== "" }]}
    role="status"
    aria-live="polite"
  >
    {notice}
  </p>
  {#if msg}<p class="failed" role="alert">{msg}</p>{/if}
  {#if timedOut && hasLive}
    <div class="refresh">
      {#if failed}<p class="meta">{h.followFailed}</p>{/if}
      <Button onclick={refresh}>{t.buttons.refresh}</Button>
    </div>
  {/if}
  {#if loading && runs === undefined}
    <div class="center"><Spinner label={h.loading} /></div>
  {:else if problem}
    <ProblemView {problem} onretry={() => void read("open")} />
  {:else if runs?.length === 0}
    <EmptyState icon="play" title={h.empty} description={h.emptyDescription} />
  {:else if runs}
    {#if anyRetry}<p class="hint">{h.hint}</p>{/if}
    <ul class="runs" aria-label={h.runs}>
      {#each runs as run (run.id)}
        <li class="run" data-run={local(run.id)} tabindex="-1">
          <div class="run-text">
            <span class="words">
              {#if badRun(run)}
                <span class="mark"><Icon name="warning" size="sm" /></span>
              {/if}
              <span class="said">{runWords(run, t)}</span>
            </span>
            {#if runExtra(run, t)}
              <span class="meta">{runExtra(run, t)}</span>
            {/if}
            {#if run.available && run.created_at}
              <time datetime={run.created_at}>{when(run.created_at)}</time>
            {/if}
          </div>
          {#if run.available && run.can_retry === true}
            <Button
              loading={busy === run.id}
              disabled={busy !== undefined && busy !== run.id}
              onclick={() => void retryRun(run)}
            >
              {t.buttons.tryAgain}
            </Button>
          {/if}
        </li>
      {/each}
    </ul>
    <Pager
      moreFailed={moreMsg}
      moreLabel={h.more}
      retryLabel={t.buttons.tryAgain}
      loadingMore={moreBusy}
      hasMore={cursor !== null}
      onmore={moreRuns}
    />
  {/if}
</section>

<style>
  .page {
    box-sizing: border-box;
    padding: var(--space-4);
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  .head {
    display: grid;
    gap: var(--space-1);
    margin-bottom: var(--space-4);
  }
  .head-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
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
  .label {
    font: var(--type-body-strong);
    letter-spacing: var(--type-body-strong-tracking);
    overflow-wrap: anywhere;
  }
  .meta,
  time {
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    overflow-wrap: anywhere;
  }
  .hint {
    margin: 0 0 var(--space-2);
    color: var(--ink-muted);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    overflow-wrap: anywhere;
  }
  .runs {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .run {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-2);
    border-bottom: 1px solid var(--line);
  }
  .run:focus {
    outline: none;
  }
  .run-text {
    display: grid;
    gap: var(--space-1);
    min-width: 0;
    flex: 1 1 12rem;
  }
  .words {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  .said {
    overflow-wrap: anywhere;
  }
  .mark {
    display: inline-flex;
    flex: none;
    color: var(--warning);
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
  .failed {
    margin: 0 0 var(--space-3);
    color: var(--danger);
    overflow-wrap: anywhere;
  }
  .refresh {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
    padding: var(--space-2) 0;
  }
  .refresh p {
    margin: 0;
    flex: 1 1 12rem;
  }
</style>

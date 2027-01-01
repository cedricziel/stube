<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    ProblemView,
    RadioGroup,
    Select,
    Spinner,
    TextField,
    tooOldToRepeat,
    unanswered,
  } from "@stube/ui";
  import {
    clientOf,
    definitionOf,
    ifMatch,
    isConflict,
    isDenied,
    local,
    newKey,
    problemFrom,
    readChoices,
    type Key,
    type Row,
    type Rule,
    type RuleInput,
    type Table,
    type TaskList,
  } from "./client.ts";
  import {
    audienceText,
    canChooseList,
    decimalFields,
    decimalValue,
    fieldError,
    firstTextField,
    problemWords,
    reviewView,
    rowName,
    sameDefinition,
    usableTable,
  } from "./model.ts";
  import Review from "./Review.svelte";
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    refreshSignal,
    rule,
    onfinished,
    onclose,
    onstopped,
  }: {
    ctx: ModuleContext;
    refreshSignal: number;
    rule?: Rule;
    onfinished: (message: string) => void;
    onclose: () => void;
    onstopped: () => void;
  } = $props();

  const client = untrack(() => clientOf(ctx));
  const t = texts();
  const editing = untrack(() => rule !== undefined);
  const start = untrack(() => (rule ? definitionOf(rule) : undefined));
  let heading = $state<HTMLElement>();
  let tables = $state.raw<Table[]>();
  let lists = $state.raw<TaskList[]>();
  let loading = $state(true);
  let initialProblem = $state.raw<ProblemError>();
  let needsTables = $state(false);
  let needsTasks = $state(false);
  let announcement = $state("");
  let tableId = $state(start ? local(start.collection_id) : "");
  let rows = $state.raw<Row[]>([]);
  let rowsNext = $state.raw<string | null>(null);
  let rowsLoading = $state(false);
  let rowsMoreLoading = $state(false);
  let rowsProblem = $state.raw<ProblemError>();
  let moreFailed = $state("");
  let rowId = $state(start ? local(start.row_id) : "");
  let rowSearch = $state("");
  let stockId = $state(start ? local(start.stock_field_id) : "");
  let minId = $state(start ? local(start.minimum_field_id) : "");
  let listId = $state(start ? local(start.list_id) : "");
  let item = $state(start?.label ?? "");
  let itemEdited = $state(editing);
  let itemError = $state("");
  let busy = $state(false);
  let failed = $state("");
  let refused = $state.raw<ProblemError>();
  let pendingCreate = $state.raw<{
    key: Key;
    body: RuleInput;
    started: number;
  }>();
  let baseRule = $state.raw<Rule | undefined>(untrack(() => rule));
  let pendingUpdate = $state.raw<{
    key: Key;
    body: RuleInput;
    revision: number;
    intent: "on" | "off";
    started: number;
  }>();
  let conflict = $state.raw<{ intent: "on" | "off" }>();
  let alive = false;
  let loadRun = 0;
  let rowsToken = 0;
  let choiceVersion = 0;
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let pendingSearch = $state(false);
  let seenSignal = untrack(() => refreshSignal);

  const table = $derived((tables ?? []).find((one) => one.id === tableId));
  const row = $derived(rows.find((one) => one.id === rowId));
  const list = $derived((lists ?? []).find((one) => one.id === listId));
  const decimals = $derived(table ? decimalFields(table) : []);
  const stock = $derived(decimals.find((one) => one.id === stockId));
  const minimum = $derived(decimals.find((one) => one.id === minId));
  const textField = $derived(table ? firstTextField(table) : undefined);
  const rowLabel = $derived(row && table ? rowName(row, table, t) : "");
  const formLocked = $derived(
    busy ||
      pendingCreate !== undefined ||
      pendingUpdate !== undefined ||
      conflict !== undefined,
  );
  const complete = $derived(Boolean(table && row && stock && minimum && list));
  const confirmDisabled = $derived(
    busy ||
      (pendingCreate === undefined &&
        pendingUpdate === undefined &&
        conflict === undefined &&
        !complete),
  );
  const confirmLabel = $derived(
    pendingCreate ? t.buttons.tryAgain : t.editor.confirm,
  );
  const visibleLists = $derived((lists ?? []).filter(canChooseList));
  const tableOptions = $derived(
    (tables ?? []).map((one) => {
      const usable = usableTable(one);
      return {
        value: one.id,
        label: one.title,
        disabled: formLocked || !usable,
        ...(usable ? {} : { description: t.editor.needsTwoDecimals }),
      };
    }),
  );
  const rowOptions = $derived(
    rows.map((one) => ({
      value: one.id,
      label: table ? rowName(one, table, t) : t.row.unnamed,
    })),
  );
  const listOptions = $derived(
    visibleLists.map((one) => ({
      value: one.id,
      label: one.name,
      description: audienceText(one, t),
      disabled: formLocked,
    })),
  );
  const stockOptions = $derived(
    decimals.map((one) => ({ value: one.id, label: one.name })),
  );
  const minimumOptions = $derived(
    decimals.map((one) => ({
      value: one.id,
      label: one.name,
      disabled: formLocked || one.id === stockId,
    })),
  );
  const review = $derived.by(() => {
    if (!table || !row || !stock || !minimum || !list) return undefined;
    const label = item.trim();
    if (label === "") return undefined;
    return reviewView(t, {
      definition: {
        collection_id: `stube:tables:collection:${table.id}`,
        row_id: `stube:tables:record:${row.id}`,
        stock_field_id: `stube:tables:field:${stock.id}`,
        minimum_field_id: `stube:tables:field:${minimum.id}`,
        list_id: `stube:tasks:list:${list.id}`,
        label,
      },
      stockName: stock.name,
      minimumName: minimum.name,
      rowName: rowLabel,
      listName: list.name,
      audience: audienceText(list, t),
      stockValue: decimalValue(row, stock.id),
      minimumValue: decimalValue(row, minimum.id),
    });
  });

  const still = () => alive && !ctx.signal.aborted;
  const locked = () => formLocked;

  function clearSearchTimer() {
    if (searchTimer === undefined) return;
    clearTimeout(searchTimer);
    searchTimer = undefined;
  }

  function clearRow(announce: string | undefined) {
    rowId = "";
    if (!itemEdited) item = "";
    itemError = "";
    if (announce !== undefined) announcement = announce;
  }

  function clearSource(announce: string | undefined) {
    tableId = "";
    rows = [];
    rowsNext = null;
    rowsProblem = undefined;
    rowsLoading = false;
    rowsMoreLoading = false;
    moreFailed = "";
    rowSearch = "";
    clearSearchTimer();
    clearRow(announce);
    stockId = "";
    minId = "";
    if (!editing || !itemEdited) {
      item = "";
      itemEdited = false;
    }
  }

  function clearList(announce: string | undefined) {
    listId = "";
    if (announce !== undefined) announcement = announce;
  }

  function clearRefusal() {
    refused = undefined;
    failed = "";
  }

  function chooseTable(id: string) {
    if (locked()) return;
    const chosen = (tables ?? []).find((one) => one.id === id);
    if (!chosen || !usableTable(chosen)) return;
    choiceVersion++;
    tableId = id;
    rows = [];
    rowsNext = null;
    rowsProblem = undefined;
    moreFailed = "";
    rowId = "";
    rowSearch = "";
    clearSearchTimer();
    stockId = "";
    minId = "";
    itemError = "";
    if (!itemEdited) item = "";
    pendingSearch = false;
    clearRefusal();
    announcement = "";
    void loadRows(chosen, "", false);
  }

  function chooseRow(id: string) {
    if (locked()) return;
    choiceVersion++;
    rowId = id;
    const chosen = rows.find((one) => one.id === id);
    if (chosen && table && !itemEdited) item = rowName(chosen, table, t);
    itemError = "";
    clearRefusal();
    announcement = "";
  }

  function chooseStock(id: string) {
    if (locked()) return;
    choiceVersion++;
    stockId = id;
    if (minId === id) minId = "";
    clearRefusal();
    announcement = "";
  }

  function chooseMin(id: string) {
    if (locked() || id === stockId) return;
    choiceVersion++;
    minId = id;
    clearRefusal();
    announcement = "";
  }

  function chooseList(id: string) {
    if (locked()) return;
    choiceVersion++;
    listId = id;
    clearRefusal();
    announcement = "";
  }

  function inputItem() {
    itemEdited = true;
    itemError = "";
    clearRefusal();
  }

  function searchRows(value: string) {
    if (locked()) return;
    rowSearch = value;
    clearSearchTimer();
    rowsToken++;
    rowsMoreLoading = false;
    rowsLoading = false;
    pendingSearch = false;
    const chosen = table;
    if (!chosen) return;
    searchTimer = setTimeout(() => {
      searchTimer = undefined;
      if (!still()) return;
      if (locked()) {
        pendingSearch = true;
        return;
      }
      void loadRows(chosen, rowSearch, false);
    }, 250);
  }

  async function rowsPage(
    chosen: Table,
    search: string,
    cursor: string | null,
  ) {
    const first = firstTextField(chosen);
    const filtered = search.trim();
    const { data } = await client.GET("/api/tables/v1/tables/{id}/rows", {
      params: {
        path: { id: chosen.id },
        query: {
          limit: 50,
          ...(cursor ? { cursor } : {}),
          ...(filtered && first
            ? {
                filter_field: first.id,
                filter_kind: "text" as const,
                filter_value: filtered,
              }
            : {}),
        },
      },
      signal: ctx.signal,
    });
    return data;
  }

  async function loadRows(chosen: Table, search: string, append: boolean) {
    const token = ++rowsToken;
    if (append) {
      rowsMoreLoading = true;
      moreFailed = "";
    } else {
      rowsLoading = true;
      rowsMoreLoading = false;
      rowsProblem = undefined;
      moreFailed = "";
    }
    try {
      const data = await rowsPage(chosen, search, append ? rowsNext : null);
      if (!still() || token !== rowsToken || tableId !== chosen.id) return;
      if (append) {
        const known = new Set(rows.map((one) => one.id));
        rows = [...rows, ...data.items.filter((one) => !known.has(one.id))];
      } else {
        rows = data.items;
        if (rowId && !rows.some((one) => one.id === rowId)) clearRow(undefined);
      }
      rowsNext = data.next_cursor;
    } catch (error) {
      if (!still() || token !== rowsToken) return;
      const next = problemFrom(error, t.editor.rowsFailed);
      if (isDenied(next)) {
        rows = [];
        rowsNext = null;
        clearRow(t.editor.lostRows);
      } else if (append) moreFailed = problemWords(next, t);
      else rowsProblem = next;
    } finally {
      if (still() && token === rowsToken) {
        rowsLoading = false;
        rowsMoreLoading = false;
      }
    }
  }

  async function refreshRows(chosen: Table, version: number) {
    const token = ++rowsToken;
    rowsLoading = true;
    rowsMoreLoading = false;
    rowsProblem = undefined;
    moreFailed = "";
    const current = () =>
      still() && token === rowsToken && tableId === chosen.id;
    try {
      const data = await rowsPage(chosen, rowSearch, null);
      if (!current()) return;
      if (version !== choiceVersion) {
        void loadChoices(true);
        return;
      }
      let nextRows = data.items;
      const nextCursor = data.next_cursor;
      if (rowId && !nextRows.some((one) => one.id === rowId)) {
        try {
          const { data: detail } = await client.GET(
            "/api/tables/v1/tables/{id}/rows/{row}",
            {
              params: { path: { id: chosen.id, row: rowId } },
              signal: ctx.signal,
            },
          );
          if (!current()) return;
          if (version !== choiceVersion) {
            void loadChoices(true);
            return;
          }
          nextRows = [
            detail,
            ...nextRows.filter((one) => one.id !== detail.id),
          ];
        } catch (error) {
          if (!current()) return;
          if (version !== choiceVersion) {
            void loadChoices(true);
            return;
          }
          const next = problemFrom(error, t.editor.rowsFailed);
          if (isDenied(next)) {
            rows = nextRows;
            rowsNext = nextCursor;
            clearRow(t.editor.lostRow);
            return;
          }
          const shown = rows.find((one) => one.id === rowId);
          if (shown)
            nextRows = [
              shown,
              ...nextRows.filter((one) => one.id !== shown.id),
            ];
        }
      }
      rows = nextRows;
      rowsNext = nextCursor;
    } catch (error) {
      if (!still() || token !== rowsToken) return;
      if (version !== choiceVersion) {
        void loadChoices(true);
        return;
      }
      if (tableId !== chosen.id) return;
      const next = problemFrom(error, t.editor.rowsFailed);
      if (isDenied(next)) {
        rows = [];
        rowsNext = null;
        clearRow(t.editor.lostRows);
      } else rowsProblem = next;
    } finally {
      if (still() && token === rowsToken) rowsLoading = false;
    }
  }

  async function loadChoices(quiet = false) {
    const run = ++loadRun;
    const version = choiceVersion;
    if (!quiet) {
      loading = true;
      initialProblem = undefined;
    }
    const choices = await readChoices(client, ctx.signal, t.editor.loadFailed);
    if (!still()) return;
    if (run !== loadRun) return;
    if (version !== choiceVersion) {
      void loadChoices(true);
      return;
    }
    let fatal: ProblemError | undefined;
    if (choices.tables.ok) {
      tables = choices.tables.value;
      needsTables = false;
    } else if (isDenied(choices.tables.problem)) {
      tables = [];
      needsTables = true;
      if (tableId) clearSource(t.editor.lostTable);
    } else fatal = choices.tables.problem;
    if (choices.lists.ok) {
      lists = choices.lists.value;
      needsTasks = false;
    } else if (isDenied(choices.lists.problem)) {
      lists = [];
      needsTasks = true;
      if (listId) clearList(t.editor.lostList);
    } else fatal = fatal ?? choices.lists.problem;
    if (!still() || run !== loadRun) return;

    if (tableId && tables !== undefined) {
      const chosen = tables.find((one) => one.id === tableId);
      if (!chosen || !usableTable(chosen)) {
        clearSource(t.editor.lostTable);
      } else {
        const fields = decimalFields(chosen);
        if (
          (stockId && !fields.some((one) => one.id === stockId)) ||
          (minId && !fields.some((one) => one.id === minId))
        ) {
          stockId = "";
          minId = "";
          announcement = t.editor.fieldsChanged;
        } else if (stockId && minId === stockId) minId = "";
      }
    }
    if (listId && lists !== undefined) {
      const chosen = lists.find((one) => one.id === listId);
      if (!chosen || !canChooseList(chosen)) clearList(t.editor.lostList);
    }
    loading = false;
    if (fatal !== undefined) {
      if (!quiet || tables === undefined || lists === undefined)
        initialProblem = fatal;
      else ctx.toast(problemWords(fatal, t), { kind: "error" });
    } else {
      initialProblem = undefined;
    }
    if (!still()) return;
    if (tableId && tables !== undefined) {
      const chosen = tables.find((one) => one.id === tableId);
      if (chosen) await refreshRows(chosen, choiceVersion);
    } else {
      rows = [];
      rowsNext = null;
      rowsLoading = false;
    }
  }

  function fillFrom(next: Rule): boolean {
    const def = definitionOf(next);
    if (!def) return false;
    baseRule = next;
    tableId = local(def.collection_id);
    rows = [];
    rowsNext = null;
    rowsLoading = false;
    rowsMoreLoading = false;
    rowsProblem = undefined;
    moreFailed = "";
    rowId = local(def.row_id);
    rowSearch = "";
    clearSearchTimer();
    pendingSearch = false;
    stockId = local(def.stock_field_id);
    minId = local(def.minimum_field_id);
    listId = local(def.list_id);
    item = def.label;
    itemEdited = true;
    itemError = "";
    announcement = "";
    clearRefusal();
    pendingUpdate = undefined;
    conflict = undefined;
    choiceVersion++;
    return true;
  }

  function buildDefinition(): RuleInput | undefined {
    if (!table || !row || !stock || !minimum || !list) return undefined;
    const label = item.trim();
    if (label === "") return undefined;
    return {
      collection_id: `stube:tables:collection:${table.id}`,
      row_id: `stube:tables:record:${row.id}`,
      stock_field_id: `stube:tables:field:${stock.id}`,
      minimum_field_id: `stube:tables:field:${minimum.id}`,
      list_id: `stube:tasks:list:${list.id}`,
      label,
    };
  }

  async function enableSaved(id: string, revision: number, body: RuleInput) {
    const enableKey = newKey();
    let notice: string;
    try {
      await client.POST("/api/workflows/v1/rules/{id}/enable", {
        params: {
          path: { id: local(id) },
          header: { ...enableKey, "If-Match": ifMatch(revision) },
        },
        body,
        signal: ctx.signal,
      });
      if (!still()) return;
      notice = t.list.turnedOn;
    } catch (error) {
      if (!still()) return;
      const next = problemFrom(error, t.editor.loadFailed);
      notice = unanswered(error)
        ? t.editor.savedNotConfirmed
        : `${t.editor.savedOff} ${problemWords(next, t)}`;
    }
    onfinished(notice);
  }

  async function sendCreate(request: {
    key: Key;
    body: RuleInput;
    started: number;
  }) {
    pendingCreate = request;
    busy = true;
    failed = "";
    refused = undefined;
    itemError = "";
    try {
      let created;
      try {
        const { data } = await client.POST("/api/workflows/v1/rules", {
          params: { header: request.key },
          body: request.body,
          signal: ctx.signal,
        });
        if (!still()) return;
        created = data;
      } catch (error) {
        if (!still()) return;
        const next = problemFrom(error, t.editor.loadFailed);
        if (unanswered(error)) {
          failed = t.editor.notConfirmed;
          return;
        }
        pendingCreate = undefined;
        refused = next;
        failed = problemWords(next, t);
        if (isDenied(next)) void loadChoices(true);
        return;
      }
      pendingCreate = undefined;
      await enableSaved(created.id, created.revision, request.body);
    } finally {
      if (still()) busy = false;
    }
  }

  async function sendUpdate(request: {
    key: Key;
    body: RuleInput;
    revision: number;
    intent: "on" | "off";
    started: number;
  }) {
    if (!baseRule) return;
    const ruleId = local(baseRule.id);
    pendingUpdate = request;
    busy = true;
    failed = "";
    refused = undefined;
    conflict = undefined;
    itemError = "";
    try {
      let saved;
      try {
        const { data } = await client.PUT("/api/workflows/v1/rules/{id}", {
          params: {
            path: { id: ruleId },
            header: {
              ...request.key,
              "If-Match": ifMatch(request.revision),
            },
          },
          body: request.body,
          signal: ctx.signal,
        });
        if (!still()) return;
        saved = data;
      } catch (error) {
        if (!still()) return;
        const next = problemFrom(error, t.editor.loadFailed);
        if (isConflict(next)) {
          pendingUpdate = undefined;
          conflict = { intent: request.intent };
          return;
        }
        if (isDenied(next)) {
          pendingUpdate = undefined;
          refused = next;
          failed = problemWords(next, t);
          void (async () => {
            if (await readRule(ruleId)) await loadChoices(true);
          })();
          return;
        }
        if (unanswered(error)) {
          failed = t.editor.notConfirmed;
          return;
        }
        pendingUpdate = undefined;
        refused = next;
        failed = problemWords(next, t);
        return;
      }
      pendingUpdate = undefined;
      baseRule = saved;
      if (request.intent === "off") {
        onfinished(t.editor.savedOffEdit);
        return;
      }
      await enableSaved(saved.id, saved.revision, request.body);
    } finally {
      if (still()) busy = false;
    }
  }

  async function readRule(id: string): Promise<Rule | undefined> {
    try {
      const { data } = await client.GET("/api/workflows/v1/rules/{id}", {
        params: { path: { id } },
        signal: ctx.signal,
      });
      if (!still()) return undefined;
      if (!data.available || (!data.enabled && !definitionOf(data))) {
        conflict = undefined;
        onstopped();
        return undefined;
      }
      if (data.enabled) {
        conflict = undefined;
        onfinished(t.editor.nowOn);
        return undefined;
      }
      return data;
    } catch (error) {
      if (!still()) return undefined;
      const next = problemFrom(error, t.editor.loadFailed);
      if (isDenied(next)) {
        conflict = undefined;
        onstopped();
        return undefined;
      }
      failed = problemWords(next, t);
      return undefined;
    }
  }

  async function resolveConflict(load: boolean) {
    if (busy || !conflict || !baseRule) return;
    const intent = conflict.intent;
    busy = true;
    failed = "";
    try {
      const fresh = await readRule(local(baseRule.id));
      if (!still() || !fresh) return;
      if (load) {
        if (!fillFrom(fresh)) {
          conflict = undefined;
          onstopped();
          return;
        }
        await loadChoices(false);
        return;
      }
      const body = buildDefinition();
      if (!body) {
        conflict = undefined;
        return;
      }
      baseRule = fresh;
      conflict = undefined;
      await sendUpdate({
        key: newKey(),
        body,
        revision: fresh.revision,
        intent,
        started: Date.now(),
      });
    } finally {
      if (still()) busy = false;
    }
  }
  async function submit(intent: "on" | "off" = "on") {
    if (busy) return;
    if (pendingCreate) {
      if (tooOldToRepeat(pendingCreate.started)) {
        onfinished(t.list.tooOld);
        return;
      }
      await sendCreate(pendingCreate);
      return;
    }
    if (pendingUpdate) {
      if (tooOldToRepeat(pendingUpdate.started)) {
        pendingUpdate = undefined;
        onfinished(t.list.tooOld);
        return;
      }
      await sendUpdate(pendingUpdate);
      return;
    }
    if (conflict) return;
    const label = item.trim();
    const length = Array.from(label).length;
    if (length === 0) {
      itemError = t.editor.itemRequired;
      return;
    }
    if (length > 200) {
      itemError = t.editor.itemTooLong;
      return;
    }
    const body = buildDefinition();
    if (!body) return;
    if (!editing) {
      await sendCreate({ key: newKey(), body, started: Date.now() });
      return;
    }
    if (!baseRule) return;
    const base = definitionOf(baseRule);
    if (base && sameDefinition(body, base)) {
      if (intent === "off") {
        onclose();
        return;
      }
      busy = true;
      failed = "";
      try {
        await enableSaved(baseRule.id, baseRule.revision, body);
      } finally {
        if (still()) busy = false;
      }
      return;
    }
    await sendUpdate({
      key: newKey(),
      body,
      revision: baseRule.revision,
      intent,
      started: Date.now(),
    });
  }

  function clearState() {
    clearSearchTimer();
    pendingSearch = false;
    rowsToken++;
    loadRun++;
    choiceVersion++;
    tables = undefined;
    lists = undefined;
    loading = false;
    initialProblem = undefined;
    needsTables = false;
    needsTasks = false;
    announcement = "";
    tableId = "";
    rows = [];
    rowsNext = null;
    rowsLoading = false;
    rowsMoreLoading = false;
    rowsProblem = undefined;
    moreFailed = "";
    rowId = "";
    rowSearch = "";
    stockId = "";
    minId = "";
    listId = "";
    item = "";
    itemEdited = false;
    itemError = "";
    busy = false;
    failed = "";
    refused = undefined;
    pendingCreate = undefined;
    pendingUpdate = undefined;
    conflict = undefined;
    baseRule = rule;
  }

  function onAbort() {
    alive = false;
    clearState();
  }

  const moreRows = () => {
    if (!table || rowsNext === null || locked()) return;
    void loadRows(table, rowSearch, true);
  };
  const retryRows = () => {
    if (table) void loadRows(table, rowSearch, false);
  };

  onMount(() => {
    alive = true;
    heading?.focus();
    ctx.signal.addEventListener("abort", onAbort);
    void loadChoices(false);
    return () => {
      alive = false;
      ctx.signal.removeEventListener("abort", onAbort);
      clearState();
    };
  });

  $effect(() => {
    const next = refreshSignal;
    if (next === seenSignal) return;
    seenSignal = next;
    if (alive) void loadChoices(true);
  });

  $effect(() => {
    if (pendingSearch && !formLocked && table && still()) {
      pendingSearch = false;
      void loadRows(table, rowSearch, false);
    }
  });
</script>

<section
  class="editor"
  aria-label={editing ? t.editor.titleEdit : t.editor.title}
>
  <h1 bind:this={heading} tabindex="-1">
    {editing ? t.editor.titleEdit : t.editor.title}
  </h1>
  <p
    class="notice"
    class:shown={announcement !== ""}
    role="status"
    aria-live="polite"
  >
    {announcement}
  </p>
  {#if needsTables || needsTasks}
    <p class="notice shown" role="status">
      {#if needsTables}<span>{t.editor.needsTables}</span>{/if}
      {#if needsTasks}<span>{t.editor.needsTasks}</span>{/if}
    </p>
  {/if}
  {#if loading && tables === undefined}
    <div class="center"><Spinner label={t.editor.loading} /></div>
  {:else if initialProblem}
    <ProblemView
      problem={initialProblem}
      onretry={() => void loadChoices(false)}
    />
  {:else}
    <div class="steps">
      <div class="step">
        {#if tableOptions.length > 0}
          <RadioGroup
            legend={t.editor.table}
            options={tableOptions}
            value={tableId}
            onchange={chooseTable}
          />
        {:else if !needsTables}
          <p class="meta">{t.editor.noTables}</p>
        {/if}
        {#if fieldError(refused, "/collection_id")}
          <p class="error">{fieldError(refused, "/collection_id")}</p>
        {/if}
      </div>

      {#if table}
        <div class="step">
          <h2>{t.editor.row}</h2>
          {#if textField}
            <TextField
              label={t.editor.search}
              value={rowSearch}
              oninput={(event: Event) => {
                if (event.currentTarget instanceof HTMLInputElement)
                  searchRows(event.currentTarget.value);
              }}
              disabled={formLocked}
              autocomplete="off"
            />
          {/if}
          {#if rowsLoading}
            <div class="inline"><Spinner label={t.editor.rowsLoading} /></div>
          {:else if rowsProblem}
            <p role="alert">{problemWords(rowsProblem, t)}</p>
            <Button onclick={retryRows}>{t.buttons.tryAgain}</Button>
          {:else if rows.length === 0}
            <p class="meta">
              {rowSearch.trim() === "" ? t.editor.noRows : t.editor.noRowsMatch}
            </p>
          {:else}
            <Select
              label={t.editor.row}
              hideLabel
              options={rowOptions}
              value={rowId}
              onchange={chooseRow}
              disabled={formLocked}
            />
          {/if}
          {#if moreFailed}<p role="alert">{moreFailed}</p>{/if}
          {#if rowsNext !== null}
            <Button
              loading={rowsMoreLoading}
              disabled={formLocked}
              onclick={moreRows}
            >
              {moreFailed ? t.buttons.tryAgain : t.editor.moreRows}
            </Button>
          {/if}
          {#if fieldError(refused, "/row_id")}
            <p class="error">{fieldError(refused, "/row_id")}</p>
          {/if}
        </div>
        <div class="step fields">
          <Select
            label={t.editor.stock}
            options={stockOptions}
            value={stockId}
            onchange={chooseStock}
            disabled={formLocked}
          />
          {#if fieldError(refused, "/stock_field_id")}
            <p class="error">{fieldError(refused, "/stock_field_id")}</p>
          {/if}
          <Select
            label={t.editor.minimum}
            options={minimumOptions}
            value={minId}
            onchange={chooseMin}
            disabled={formLocked}
          />
          {#if fieldError(refused, "/minimum_field_id")}
            <p class="error">{fieldError(refused, "/minimum_field_id")}</p>
          {/if}
        </div>
      {/if}

      <div class="step">
        {#if !needsTasks}
          {#if visibleLists.length === 0}
            <p class="meta">{t.editor.noList}</p>
          {:else}
            <RadioGroup
              legend={t.editor.list}
              options={listOptions}
              value={listId}
              onchange={chooseList}
            />
          {/if}
        {/if}
        {#if fieldError(refused, "/list_id")}
          <p class="error">{fieldError(refused, "/list_id")}</p>
        {/if}
      </div>

      <div class="step">
        <TextField
          label={t.editor.item}
          description={t.editor.itemDescription}
          bind:value={item}
          oninput={inputItem}
          error={itemError === "" ? undefined : itemError}
          pointer="/label"
          problem={refused}
          disabled={formLocked}
          autocomplete="off"
        />
      </div>

      <div class="step">
        <h2>{t.editor.review}</h2>
        {#if review}
          <Review {review} />
        {:else}
          <p class="meta">{t.editor.reviewPending}</p>
        {/if}
      </div>

      {#if failed}<p role="alert">{failed}</p>{/if}
      {#if conflict}
        <p role="alert">{t.editor.changedElsewhere}</p>
        <div class="actions">
          <Button disabled={busy} onclick={onclose}>{t.editor.cancel}</Button>
          <Button disabled={busy} onclick={() => void resolveConflict(true)}>
            {t.editor.loadNewer}
          </Button>
          <Button
            variant="primary"
            loading={busy}
            onclick={() => void resolveConflict(false)}
          >
            {t.editor.useMine}
          </Button>
        </div>
      {:else}
        <div class="actions">
          <Button disabled={busy} onclick={onclose}>{t.editor.cancel}</Button>
          {#if editing}
            {#if !pendingUpdate}
              <Button
                disabled={confirmDisabled}
                onclick={() => void submit("off")}
              >
                {t.editor.saveOff}
              </Button>
            {/if}
            <Button
              variant="primary"
              loading={busy}
              disabled={confirmDisabled}
              onclick={() => void submit("on")}
            >
              {pendingUpdate ? t.buttons.tryAgain : t.editor.saveAndTurnOn}
            </Button>
          {:else}
            <Button
              variant="primary"
              loading={busy}
              disabled={confirmDisabled}
              onclick={() => void submit()}
            >
              {confirmLabel}
            </Button>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</section>

<style>
  .editor {
    box-sizing: border-box;
    min-height: 100%;
    padding: var(--space-4);
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  h1 {
    margin: 0 0 var(--space-4);
    font: var(--type-title);
    letter-spacing: var(--type-title-tracking);
    overflow-wrap: anywhere;
  }
  h1:focus {
    outline: none;
  }
  .notice {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
    margin: 0;
  }
  .notice.shown {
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
  .steps {
    display: grid;
    gap: var(--space-4);
    max-width: 40rem;
  }
  .step {
    display: grid;
    gap: var(--space-2);
    min-width: 0;
  }
  .fields {
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr));
    gap: var(--space-3);
  }
  h2 {
    margin: 0;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  .center {
    display: grid;
    place-items: center;
    padding: var(--space-8);
  }
  .inline {
    display: grid;
    place-items: start;
  }
  .meta {
    margin: 0;
    color: var(--ink-muted);
    overflow-wrap: anywhere;
  }
  .error,
  [role="alert"] {
    margin: 0;
    color: var(--danger);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>

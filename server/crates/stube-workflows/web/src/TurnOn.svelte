<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, Dialog, tooOldToRepeat, unanswered } from "@stube/ui";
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
    type Rule,
    type RuleInput,
  } from "./client.ts";
  import {
    audienceText,
    canChooseList,
    decimalValue,
    problemWords,
    reviewView,
    rowName,
    type ReviewView,
  } from "./model.ts";
  import Review from "./Review.svelte";
  import { texts } from "./texts/index.ts";

  interface Pending {
    key: Key;
    body: RuleInput;
    ruleId: string;
    revision: number;
    started: number;
  }

  let {
    ctx,
    rule,
    refreshSignal,
    onclose,
    ondone,
  }: {
    ctx: ModuleContext;
    rule: Rule;
    refreshSignal: number;
    onclose: () => void;
    ondone: (result: { next?: Rule; notice: string; reload?: boolean }) => void;
  } = $props();
  const client = untrack(() => clientOf(ctx));
  const t = texts();
  let loaded = $state.raw<{
    id: string;
    revision: number;
    review: ReviewView;
  }>();
  let busy = $state(false);
  let failed = $state("");
  let pending = $state.raw<Pending>();
  let alive = false;
  let run = 0;
  let seenSignal = untrack(() => refreshSignal);
  const open = $derived(loaded !== undefined || failed !== "");
  const still = () => alive && !ctx.signal.aborted;
  const stop = () => {
    ondone({ notice: t.list.stopped, reload: true });
  };

  function readFailure(problem: ProblemError) {
    if (isDenied(problem)) stop();
    else failed = problemWords(problem, t);
  }

  async function readFresh() {
    const token = ++run;
    const fallback = t.list.loadFailed;
    try {
      const [freshAnswer, choices] = await Promise.all([
        client.GET("/api/workflows/v1/rules/{id}", {
          params: { path: { id: local(rule.id) } },
          signal: ctx.signal,
        }),
        readChoices(client, ctx.signal, fallback),
      ]);
      if (!still() || token !== run) return;
      const definition = definitionOf(freshAnswer.data);
      if (!definition) {
        stop();
        return;
      }
      if (freshAnswer.data.enabled) {
        ondone({ notice: t.list.changed, reload: true });
        return;
      }
      if (!choices.tables.ok) {
        readFailure(choices.tables.problem);
        return;
      }
      if (!choices.lists.ok) {
        readFailure(choices.lists.problem);
        return;
      }
      const table = choices.tables.value.find(
        (one) =>
          `stube:tables:collection:${one.id}` === definition.collection_id,
      );
      const list = choices.lists.value.find(
        (one) => `stube:tasks:list:${one.id}` === definition.list_id,
      );
      const field = (id: string) =>
        table?.fields.find(
          (one) =>
            one.kind === "decimal" && `stube:tables:field:${one.id}` === id,
        );
      const stock = field(definition.stock_field_id);
      const minimum = field(definition.minimum_field_id);
      if (!table || !list || !canChooseList(list) || !stock || !minimum) {
        stop();
        return;
      }
      const { data: row } = await client.GET(
        "/api/tables/v1/tables/{id}/rows/{row}",
        {
          params: { path: { id: table.id, row: local(definition.row_id) } },
          signal: ctx.signal,
        },
      );
      if (!still() || token !== run) return;
      loaded = {
        id: freshAnswer.data.id,
        revision: freshAnswer.data.revision,
        review: reviewView(t, {
          definition,
          stockName: stock.name,
          minimumName: minimum.name,
          rowName: rowName(row, table, t),
          listName: list.name,
          audience: audienceText(list, t),
          stockValue: decimalValue(row, stock.id),
          minimumValue: decimalValue(row, minimum.id),
        }),
      };
      failed = "";
    } catch (error) {
      if (!still() || token !== run) return;
      readFailure(problemFrom(error, fallback));
    }
  }

  async function confirm() {
    if (busy || !loaded) return;
    if (pending && tooOldToRepeat(pending.started)) {
      pending = undefined;
      ondone({ notice: t.list.tooOld, reload: true });
      return;
    }
    const request = pending ?? {
      key: newKey(),
      body: loaded.review.definition,
      ruleId: loaded.id,
      revision: loaded.revision,
      started: Date.now(),
    };
    pending = request;
    busy = true;
    failed = "";
    try {
      const { data } = await client.POST(
        "/api/workflows/v1/rules/{id}/enable",
        {
          params: {
            path: { id: local(request.ruleId) },
            header: { ...request.key, "If-Match": ifMatch(request.revision) },
          },
          body: request.body,
          signal: ctx.signal,
        },
      );
      if (!still()) return;
      pending = undefined;
      ondone({ next: data, notice: t.list.turnedOn });
    } catch (error) {
      if (!still()) return;
      const next = problemFrom(error, t.list.loadFailed);
      if (isConflict(next)) {
        pending = undefined;
        ondone({ notice: t.list.changed, reload: true });
      } else if (unanswered(error)) {
        failed = t.list.notConfirmed;
      } else {
        pending = undefined;
        if (isDenied(next)) ondone({ notice: t.list.stopped, reload: true });
        else failed = problemWords(next, t);
      }
    } finally {
      if (still()) busy = false;
    }
  }

  const close = () => {
    if (!busy) onclose();
  };

  onMount(() => {
    alive = true;
    void readFresh();
    return () => {
      alive = false;
      run++;
    };
  });

  $effect(() => {
    const next = refreshSignal;
    if (next === seenSignal) return;
    seenSignal = next;
    if (alive && !busy) void readFresh();
  });
</script>

{#if open}
  <Dialog {open} locked={busy} title={t.confirm.title} onclose={close}>
    {#if loaded}<Review review={loaded.review} />{/if}
    {#if failed}<p role="alert">{failed}</p>{/if}
    {#snippet actions()}
      <Button disabled={busy} onclick={close}>{t.confirm.cancel}</Button>
      <Button
        variant="primary"
        loading={busy}
        disabled={!loaded}
        onclick={() => void confirm()}
      >
        {pending ? t.buttons.tryAgain : t.confirm.action}
      </Button>
    {/snippet}
  </Dialog>
{/if}

<style>
  :global(.dialog) p[role="alert"] {
    margin: 0;
    color: var(--danger);
    overflow-wrap: anywhere;
  }
</style>

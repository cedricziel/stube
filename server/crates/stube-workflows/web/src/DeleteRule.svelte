<script lang="ts">
  import { untrack } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, tooOldToRepeat, unanswered } from "@stube/ui";
  import {
    clientOf,
    ifMatch,
    isConflict,
    isDenied,
    local,
    newKey,
    problemFrom,
    type DisableRequest,
    type Rule,
  } from "./client.ts";
  import { problemWords } from "./model.ts";
  import { texts } from "./texts/index.ts";
  let {
    ctx,
    rule,
    listName,
    onclose,
    ondone,
  }: {
    ctx: ModuleContext;
    rule: Rule;
    listName: string;
    onclose: () => void;
    ondone: (notice: string, ruleId?: string) => void;
  } = $props();
  const client = untrack(() => clientOf(ctx));
  const t = texts();
  let busy = $state(false);
  let pending = $state.raw<DisableRequest>();
  let failed = $state("");
  function close() {
    if (!busy) onclose();
  }
  async function confirm() {
    if (busy) return;
    if (pending && tooOldToRepeat(pending.started)) {
      pending = undefined;
      busy = true;
      ondone(t.list.tooOld);
      return;
    }
    const hadPending = pending !== undefined;
    const request = pending ?? {
      key: newKey(),
      ruleId: rule.id,
      revision: rule.revision,
      started: Date.now(),
    };
    pending = request;
    busy = true;
    failed = "";
    try {
      await client.DELETE("/api/workflows/v1/rules/{id}", {
        params: {
          path: { id: local(request.ruleId) },
          header: { ...request.key, "If-Match": ifMatch(request.revision) },
        },
        signal: ctx.signal,
      });
      if (ctx.signal.aborted) return;
      pending = undefined;
      ondone("", request.ruleId);
    } catch (error) {
      if (ctx.signal.aborted) return;
      const next = problemFrom(error, t.list.loadFailed);
      if (next.status === 404 && hadPending) {
        pending = undefined;
        ondone("", request.ruleId);
      } else if (isConflict(next) || isDenied(next)) {
        pending = undefined;
        ondone(isConflict(next) ? t.list.changed : t.list.stopped);
      } else {
        if (unanswered(error)) failed = t.list.notConfirmed;
        else {
          pending = undefined;
          failed = problemWords(next, t);
        }
        busy = false;
      }
    }
  }
</script>

<Dialog open locked={busy} title={t.remove.title} onclose={close}>
  <div class="dialog-copy">
    {#if rule.available}
      <p class="label">{rule.label ?? t.list.unnamed}</p>
      <p class="meta">{listName}</p>
    {:else}
      <p class="meta">{t.list.stopped}</p>
    {/if}
    <p>{t.remove.warning}</p>
    <p>{t.remove.history}</p>
    {#if failed}<p role="alert">{failed}</p>{/if}
  </div>
  {#snippet actions()}
    <Button disabled={busy} onclick={close}>{t.remove.cancel}</Button>
    <Button variant="danger" loading={busy} onclick={() => void confirm()}>
      {pending ? t.buttons.tryAgain : t.remove.action}
    </Button>
  {/snippet}
</Dialog>

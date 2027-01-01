<script lang="ts">
  import { untrack } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, tooOldToRepeat } from "@stube/ui";
  import {
    clientOf,
    newKey,
    sendDisable,
    type DisableRequest,
    type Rule,
  } from "./client.ts";
  import { problemWords } from "./model.ts";
  import { texts } from "./texts/index.ts";
  let {
    ctx,
    rule,
    onclose,
    ondone,
    onbusy,
  }: {
    ctx: ModuleContext;
    rule: Rule;
    onclose: () => void;
    ondone: (notice: string, rule?: Rule) => void;
    onbusy: (busy: boolean) => void;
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
    const request = pending ?? {
      key: newKey(),
      ruleId: rule.id,
      revision: rule.revision,
      started: Date.now(),
    };
    pending = request;
    busy = true;
    failed = "";
    onbusy(true);
    const result = await sendDisable(
      client,
      request,
      ctx.signal,
      t.list.loadFailed,
    );
    if (ctx.signal.aborted || result.kind === "late") return;
    if (result.kind === "unanswered") failed = t.list.notConfirmed;
    else if (result.kind === "failed") {
      pending = undefined;
      failed = problemWords(result.problem, t);
    } else {
      pending = undefined;
      if (result.kind === "ok") ondone("", result.rule);
      else ondone(result.kind === "conflict" ? t.list.changed : t.list.stopped);
    }
    if (result.kind === "unanswered" || result.kind === "failed") busy = false;
    onbusy(false);
  }
</script>

<Dialog open locked={busy} title={t.change.title} onclose={close}>
  <div class="dialog-copy">
    <p>{t.change.offFirst}</p>
    {#if failed}<p role="alert">{failed}</p>{/if}
  </div>
  {#snippet actions()}
    <Button disabled={busy} onclick={close}>{t.change.cancel}</Button>
    <Button variant="primary" loading={busy} onclick={() => void confirm()}>
      {pending ? t.buttons.tryAgain : t.change.action}
    </Button>
  {/snippet}
</Dialog>

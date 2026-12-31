<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    Dialog,
    Select,
    TextField,
    tooOldToRepeat,
    unanswered,
    type IconName,
  } from "@stube/ui";
  import {
    clientOf,
    isDenied,
    local,
    newKey,
    type HouseholdApp,
    type Table,
  } from "./client.ts";
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    table,
    onpublished,
    ondenied,
    onclose,
  }: {
    ctx: ModuleContext;
    table: Table;
    onpublished: (app: HouseholdApp) => void;
    ondenied: (problem: ProblemError) => void;
    onclose: () => void;
  } = $props();

  const client = untrack(() => clientOf(ctx));
  const t = texts();
  const iconOptions: readonly { value: IconName; label: string }[] = [
    { value: "grid", label: t.app.icons.grid },
    { value: "folder", label: t.app.icons.folder },
    { value: "list", label: t.app.icons.list },
    { value: "archive", label: t.app.icons.archive },
    { value: "file-text", label: t.app.icons.document },
    { value: "check", label: t.app.icons.check },
  ];
  let name = $state(untrack(() => table.title));
  let icon = $state<IconName>("grid");
  let failed = $state("");
  let refused = $state.raw<ProblemError>();
  let busy = $state(false);
  let alive = true;

  function prepare(label: string, chosen: IconName) {
    const key = newKey();
    const body = { table_id: local(table.id), name: label, icon: chosen };
    return {
      started: Date.now(),
      send: () =>
        client.POST("/api/tables/v1/apps", {
          params: { header: key },
          body,
          signal: ctx.signal,
        }),
    };
  }

  let pending = $state.raw<ReturnType<typeof prepare>>();
  const locked = $derived(busy || pending !== undefined);

  async function publish() {
    if (busy) return;
    if (pending && tooOldToRepeat(pending.started)) {
      pending = undefined;
      failed = t.app.tooOld;
      return;
    }
    const label = name.trim();
    if (!label) {
      failed = t.app.enterName;
      return;
    }
    const request = pending ?? (pending = prepare(label, icon));
    busy = true;
    failed = "";
    refused = undefined;
    try {
      const { data } = await request.send();
      if (!alive || ctx.signal.aborted) return;
      pending = undefined;
      onpublished(data);
      onclose();
    } catch (error) {
      if (!alive || ctx.signal.aborted) return;
      const problem = error instanceof ProblemError ? error : undefined;
      if (problem === undefined) {
        failed = t.app.notConfirmed;
      } else if (isDenied(problem)) {
        pending = undefined;
        ondenied(problem);
      } else if (!unanswered(problem)) {
        pending = undefined;
        refused = problem;
        const details = problem.errors.map(({ detail }) => detail).join(" ");
        failed = details !== "" ? details : (problem.detail ?? problem.title);
      } else {
        failed = t.app.notConfirmed;
      }
    } finally {
      if (alive) busy = false;
    }
  }

  onDestroy(() => {
    alive = false;
  });
</script>

<Dialog
  locked={busy}
  bind:open={
    () => true,
    (open) => {
      if (!open) onclose();
    }
  }
  title={t.app.publish}
  description={t.app.about}
>
  <form
    onsubmit={(event) => {
      event.preventDefault();
      void publish();
    }}
  >
    <fieldset disabled={locked}>
      <TextField
        label={t.app.name}
        bind:value={name}
        maxlength={80}
        autocomplete="off"
        pointer="/name"
        problem={refused}
      />
      <Select label={t.app.icon} options={iconOptions} bind:value={icon} />
    </fieldset>
    {#if failed}<p class="problem" role="alert">{failed}</p>{/if}
  </form>
  {#snippet actions()}
    <Button disabled={busy} onclick={onclose}>{t.buttons.cancel}</Button>
    <Button
      variant="primary"
      loading={busy}
      disabled={busy}
      onclick={() => void publish()}
    >
      {pending && !busy ? t.buttons.tryAgain : t.app.action}
    </Button>
  {/snippet}
</Dialog>

<style>
  form,
  fieldset {
    display: grid;
    gap: var(--space-3);
    min-width: 0;
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
  }
  .problem {
    margin: 0;
    color: var(--danger);
  }
</style>

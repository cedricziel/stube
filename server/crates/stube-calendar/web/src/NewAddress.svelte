<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import { tick, untrack } from "svelte";
  import type { Calendar } from "./api.ts";
  import { attempt, KeyedSave } from "./attempt.svelte.ts";
  import { clientOf, local, newKey } from "./client.ts";
  import AddressField from "./AddressField.svelte";
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    calendar,
    done,
  }: {
    ctx: ModuleContext;
    calendar: Calendar;
    done: (saved?: Calendar, denied?: ProblemError) => void;
  } = $props();

  const all = texts();
  const t = all.subscription;
  const w = t.newAddress;
  const id = untrack(() => local(calendar.id));
  const name = untrack(() => calendar.name);
  let address = $state("");
  const save = new KeyedSave<Calendar>();
  let invalid = $state<string>();
  let form = $state<HTMLFormElement>();
  const locked = $derived(save.locked);

  function prepare() {
    const header = newKey();
    const value = address;
    const send = async (): Promise<Calendar> =>
      (
        await clientOf(ctx).PUT("/api/calendar/v1/calendars/{id}/address", {
          params: { path: { id }, header },
          body: { address: value },
        })
      ).data;
    return { started: Date.now(), send };
  }

  function close() {
    address = "";
    done();
  }

  async function submit() {
    await attempt(save, {
      aborted: () => ctx.signal.aborted,
      before: () => {
        invalid = undefined;
      },
      prepare,
      done: (saved) => {
        address = "";
        done(saved);
      },
      invalid: () => {
        invalid = w.invalid;
      },
      limited: (wait, problem) => {
        save.failed =
          wait !== undefined
            ? t.rateLimited(wait)
            : (problem.detail ?? problem.title);
      },
      refused: (detail) => {
        save.failed = detail;
      },
      signedOut: () => {
        save.failed = w.signedOut;
      },
      denied: (problem) => {
        address = "";
        done(undefined, problem);
      },
      lost: () => {
        save.failed = w.unknown;
      },
      tooOld: () => {
        save.failed = w.tooOld;
      },
    });
    await showInvalid();
  }

  async function showInvalid() {
    await tick();
    form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  }
</script>

<Dialog
  locked={save.busy}
  bind:open={
    () => true,
    (open) => {
      if (!open) close();
    }
  }
  title={w.title(name)}
  description={w.description}
>
  <form
    bind:this={form}
    novalidate
    onsubmit={(event) => {
      event.preventDefault();
      void submit();
    }}
  >
    <fieldset disabled={locked}>
      <AddressField bind:value={address} error={invalid} disabled={locked} />
    </fieldset>
    {#if save.failed}<p role="alert">{save.failed}</p>{/if}
  </form>
  {#snippet actions()}
    <Button disabled={save.busy} onclick={close}>
      {save.unconfirmed && !save.busy ? all.close : all.cancel}
    </Button>
    <Button variant="primary" loading={save.busy} onclick={() => void submit()}>
      {save.unconfirmed && !save.busy ? all.tryAgain : w.save}
    </Button>
  {/snippet}
</Dialog>

<style>
  form,
  fieldset {
    display: grid;
    gap: var(--space-4);
    min-width: 0;
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
  }
  p {
    margin: 0;
    color: var(--danger);
  }
</style>

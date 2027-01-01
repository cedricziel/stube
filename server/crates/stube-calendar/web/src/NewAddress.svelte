<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, Dialog, tooOldToRepeat, unanswered } from "@stube/ui";
  import { tick, untrack } from "svelte";
  import { signedOut, type Calendar } from "./api.ts";
  import { clientOf, local, newKey, retryAfter } from "./client.ts";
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
  let busy = $state(false);
  let invalid = $state<string>();
  let failed = $state<string>();
  /** A request that may have arrived. It is only sent again as it was. */
  let unconfirmed = $state.raw<ReturnType<typeof prepare>>();
  let form = $state<HTMLFormElement>();
  const locked = $derived(busy || unconfirmed !== undefined);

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

  async function save() {
    if (busy) return;
    failed = undefined;
    invalid = undefined;
    if (unconfirmed && tooOldToRepeat(unconfirmed.started)) {
      unconfirmed = undefined;
      failed = w.tooOld;
      return;
    }
    const sent = (unconfirmed ??= prepare());
    busy = true;
    try {
      const saved = await sent.send();
      address = "";
      done(saved);
    } catch (error) {
      if (ctx.signal.aborted) return;
      const problem = error instanceof ProblemError ? error : undefined;
      if (signedOut(error)) {
        failed = w.signedOut;
      } else if (problem && [401, 403, 404].includes(problem.status)) {
        address = "";
        done(undefined, problem);
        return;
      } else if (problem?.status === 400) {
        unconfirmed = undefined;
        invalid = w.invalid;
      } else if (problem?.status === 429) {
        unconfirmed = undefined;
        const wait = retryAfter(problem);
        failed =
          wait !== undefined
            ? t.rateLimited(wait)
            : (problem.detail ?? problem.title);
      } else if (problem && !unanswered(problem)) {
        unconfirmed = undefined;
        failed = problem.errors[0]?.detail ?? problem.detail ?? problem.title;
      } else {
        failed = w.unknown;
      }
    } finally {
      busy = false;
    }
    await showInvalid();
  }

  async function showInvalid() {
    await tick();
    form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  }
</script>

<Dialog
  locked={busy}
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
      void save();
    }}
  >
    <fieldset disabled={locked}>
      <AddressField bind:value={address} error={invalid} disabled={locked} />
    </fieldset>
    {#if failed}<p role="alert">{failed}</p>{/if}
  </form>
  {#snippet actions()}
    <Button disabled={busy} onclick={close}>
      {unconfirmed && !busy ? all.close : all.cancel}
    </Button>
    <Button variant="primary" loading={busy} onclick={() => void save()}>
      {unconfirmed && !busy ? all.tryAgain : w.save}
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

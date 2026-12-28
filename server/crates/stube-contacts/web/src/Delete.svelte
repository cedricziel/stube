<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import { untrack } from "svelte";
  import { path, request, signedOut, type Card } from "./api.ts";

  type Result = "cancelled" | "deleted" | "changed" | "denied";
  let {
    ctx,
    card,
    busy = $bindable(),
    done,
  }: {
    ctx: ModuleContext;
    /** The contact in the revision that the person has seen. */
    card: Card;
    /** The deletion was sent and is not answered yet. */
    busy: boolean;
    /** `denied` carries the problem when the person may no longer see the contacts. */
    done: (result: Result, denied?: ProblemError) => void;
  } = $props();
  let failed = $state<string>();
  // One key for every attempt, so that a retry after a lost answer deletes once.
  const init = untrack(() => ({
    method: "DELETE",
    headers: {
      "If-Match": JSON.stringify(card.revision),
      "Idempotency-Key": JSON.stringify(crypto.randomUUID()),
    },
  }));

  async function remove() {
    if (busy) return;
    busy = true;
    failed = undefined;
    try {
      await request(ctx, path(card.href), init);
      done("deleted");
    } catch (error) {
      if (ctx.signal.aborted) return;
      const status = error instanceof ProblemError ? error.status : 0;
      if (status === 404) done("deleted");
      else if (status === 412) done("changed");
      else if (signedOut(error))
        failed =
          "You are signed out, so nothing can be deleted here. Reload the page and sign in again.";
      else if (status === 403) done("denied", error as ProblemError);
      else
        failed =
          "The server did not answer, so it is not known whether it was deleted. Try again: it is deleted only once.";
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  locked={busy}
  bind:open={
    () => true,
    (open) => {
      if (!open) done("cancelled");
    }
  }
  title={`Delete “${card.contact.name}”?`}
  description="This deletes the contact for everyone in the household and on their phones."
>
  {#if failed}
    <p role="alert">{failed}</p>
  {/if}
  {#snippet actions()}
    <Button
      disabled={busy}
      onclick={() => {
        done("cancelled");
      }}
    >
      Cancel
    </Button>
    <Button variant="danger" loading={busy} onclick={() => void remove()}>
      Delete contact
    </Button>
  {/snippet}
</Dialog>

<style>
  p {
    margin: 0;
    color: var(--danger);
  }
</style>

<script lang="ts">
  import { untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import { request, type Target } from "./agenda.ts";

  type Result = "cancelled" | "deleted" | "changed" | "denied";
  let {
    ctx,
    target,
    done,
  }: {
    ctx: ModuleContext;
    target: Target;
    /** `denied` carries the problem when the person may no longer see the calendar. */
    done: (result: Result, denied?: ProblemError) => Promise<void>;
  } = $props();
  let busy = $state(false);
  let failed = $state(false);
  // One key for every attempt, so that a retry after a lost answer deletes once.
  const init = untrack(() => ({
    method: "DELETE",
    headers: {
      "If-Match": target.etag,
      "Idempotency-Key": JSON.stringify(crypto.randomUUID()),
    },
  }));

  async function remove() {
    busy = true;
    failed = false;
    try {
      await request(ctx, target.path, init);
      void done("deleted");
    } catch (error) {
      const status = error instanceof ProblemError ? error.status : 0;
      if (status === 404) void done("deleted");
      else if (status === 412) void done("changed");
      else if (status === 401 || status === 403)
        void done("denied", error as ProblemError);
      else failed = true;
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  bind:open={
    () => true,
    (open) => {
      if (!open) void done("cancelled");
    }
  }
  title="Delete “{target.title}”?"
  description={target.repeats
    ? "This deletes the event with all its days, for everyone in the household and on their phones."
    : "This deletes the event for everyone in the household and on their phones."}
>
  {#if failed}
    <p role="alert">Could not confirm the deletion. Try again.</p>
  {/if}
  {#snippet actions()}
    <Button
      onclick={() => {
        void done("cancelled");
      }}
    >
      Cancel
    </Button>
    <Button variant="danger" loading={busy} onclick={() => void remove()}>
      Delete event
    </Button>
  {/snippet}
</Dialog>

<style>
  p {
    margin: 0;
    color: var(--danger);
  }
</style>

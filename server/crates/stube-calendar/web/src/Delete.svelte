<script lang="ts">
  import { untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import { dayPath, request, type Calendar, type Opened } from "./api.ts";

  type Result = "cancelled" | "deleted" | "changed" | "denied";
  let {
    ctx,
    opened,
    kind,
    day,
    busy = $bindable(),
    done,
  }: {
    ctx: ModuleContext;
    /** The event, or the day of it, to delete. */
    opened: Opened;
    kind: Calendar["kind"];
    /** That day in words. */
    day: string;
    /** The deletion was sent and is not answered yet. */
    busy: boolean;
    /** `denied` carries the problem when the person may no longer see the calendar. */
    done: (result: Result, denied?: ProblemError) => Promise<void>;
  } = $props();
  let failed = $state<string>();
  const where = $derived(
    kind === "private"
      ? "here and on your phone"
      : "for everyone in the household and on their phones",
  );
  const one = $derived(opened.repeats && opened.recurrence !== null);
  // One key for every attempt, so that a retry after a lost answer deletes once.
  const init = untrack(() => ({
    method: "DELETE",
    headers: {
      "If-Match": opened.etag,
      "Idempotency-Key": JSON.stringify(crypto.randomUUID()),
    },
  }));

  async function remove() {
    busy = true;
    failed = undefined;
    try {
      await request(ctx, dayPath(opened), init);
      void done("deleted");
    } catch (error) {
      const status = error instanceof ProblemError ? error.status : 0;
      if (status === 404) void done("deleted");
      else if (status === 412) void done("changed");
      else if (status === 401 || status === 403)
        void done("denied", error as ProblemError);
      else
        failed =
          (status === 400
            ? (error as ProblemError).errors[0]?.detail
            : undefined) ??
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
      if (!open) void done("cancelled");
    }
  }
  title={one
    ? `Delete “${opened.title}” on ${day}?`
    : `Delete “${opened.title}”?`}
  description={one
    ? `The other days stay. This deletes the day ${where}.`
    : `This deletes the event${opened.repeats ? " with all its days," : ""} ${where}.`}
>
  {#if failed}
    <p role="alert">{failed}</p>
  {/if}
  {#snippet actions()}
    <Button
      disabled={busy}
      onclick={() => {
        void done("cancelled");
      }}
    >
      Cancel
    </Button>
    <Button variant="danger" loading={busy} onclick={() => void remove()}>
      {one ? "Delete this day" : "Delete event"}
    </Button>
  {/snippet}
</Dialog>

<style>
  p {
    margin: 0;
    color: var(--danger);
  }
</style>

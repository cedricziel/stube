<script lang="ts">
  import { onMount } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { createApiClient } from "@stube/sdk/client";
  import type { components, paths } from "@stube/sdk/openapi";
  import { RestoreDialog } from "@stube/ui";

  type Deletion = components["schemas"]["RecentDeletion"];
  type Row = Deletion & { name: string };

  let {
    ctx,
    list,
    mine,
    done,
    lost,
  }: {
    ctx: ModuleContext;
    /** The ID of the list that the tasks were in. */
    list: string;
    /** Whether only the person themselves sees that list. */
    mine: boolean;
    /** Closes the dialog, with what came back. */
    done: (restored?: string) => void;
    /** The list is gone, or the person may not use it any more. */
    lost: (problem: ProblemError) => void;
  } = $props();

  const client = $derived(createApiClient<paths>(ctx.api));
  const day = $derived(
    new Intl.DateTimeFormat(ctx.session.locale, { dateStyle: "long" }),
  );
  let rows = $state.raw<Row[]>();
  let restoring = $state<string>();
  let failed = $state<string>();
  /** One key for every try to restore a row, so that a lost answer does no harm. */
  const keys: Record<string, { "Idempotency-Key": string }> = {};

  /** Only clearing completed tasks removes several at once. */
  const named = (row: Deletion) =>
    row.count === 1
      ? (row.names[0] ?? "")
      : String(row.count) + " completed tasks";
  function about({ names, count, restorable_until }: Row) {
    const until = "until " + day.format(new Date(restorable_until));
    if (count === 1) return "Can be restored " + until;
    const more = count - names.length;
    return (
      names.join(", ") +
      (more > 0 ? ` and ${String(more)} more` : "") +
      ", " +
      until
    );
  }
  function refused(error: unknown, words: string, missing = false) {
    if (ctx.signal.aborted) return;
    if (
      error instanceof ProblemError &&
      ([401, 403].includes(error.status) || (missing && error.status === 404))
    )
      lost(error);
    else failed = words;
  }
  async function load() {
    failed = undefined;
    try {
      const read: Row[] = [];
      let after: { cursor?: string } | undefined = {};
      while (after) {
        const { data }: { data: { items: Deletion[]; next_cursor: string | null } } =
          await client.GET("/api/tasks/v1/lists/{id}/deletions", {
            params: { path: { id: list }, query: { limit: 200, ...after } },
            signal: ctx.signal,
          });
        read.push(...data.items.map((row) => ({ ...row, name: named(row) })));
        after = data.next_cursor ? { cursor: data.next_cursor } : undefined;
      }
      rows = read;
    } catch (error) {
      refused(error, "Could not load the deleted tasks.", true);
    }
  }
  async function restore({ id, name }: Row) {
    restoring = id;
    failed = undefined;
    const header = (keys[id] ??= {
      "Idempotency-Key": '"' + crypto.randomUUID() + '"',
    });
    try {
      await client.POST("/api/tasks/v1/deletions/{id}/restore", {
        params: { path: { id }, header },
        signal: ctx.signal,
      });
      done(name);
    } catch (error) {
      if (error instanceof ProblemError && error.status === 404) {
        // Its 30 days ended.
        rows = rows?.filter((row) => row.id !== id);
        await load();
        failed ??= `“${name}” cannot be restored any more.`;
      } else
        refused(
          error,
          "The server did not answer, so it is not known whether it was restored. Try again: it is restored only once.",
        );
    } finally {
      restoring = undefined;
    }
  }
  onMount(() => void load());
</script>

<RestoreDialog
  title="Recently deleted"
  description={"You can restore a task for 30 days. " +
    (mine ? "Only you see this." : "Everyone who can use this list sees this.")}
  items={rows}
  {about}
  none="Nothing was deleted from this list in the last 30 days."
  {failed}
  {restoring}
  onrestore={(row: Row) => void restore(row)}
  onretry={() => void load()}
  onclose={() => {
    done();
  }}
/>

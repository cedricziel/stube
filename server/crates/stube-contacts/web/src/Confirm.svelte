<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import { untrack } from "svelte";
  import { request, signedOut, type Card, type Outcome } from "./api.ts";

  let {
    ctx,
    card,
    path,
    method,
    body,
    title,
    description,
    action,
    danger = false,
    lost,
    told,
    busy = $bindable(),
    done,
  }: {
    ctx: ModuleContext;
    /** The contact in the revision that the person has seen. */
    card: Card;
    path: string;
    method: "DELETE" | "POST";
    body?: object;
    title: string;
    description: string;
    /** The words of the button that does it. */
    action: string;
    danger?: boolean;
    /** What to say without a sign-in, and when nobody knows whether it was done. */
    lost: { out: string; unknown: string };
    /** What to say for an answer of this kind. */
    told?: Record<number, string>;
    /** The request was sent and is not answered yet. */
    busy: boolean;
    done: (outcome: Outcome) => void;
  } = $props();
  let failed = $state<string>();
  // One key for every attempt, so that a retry after a lost answer does it once.
  const init = untrack(() => ({
    method,
    headers: {
      "If-Match": JSON.stringify(card.revision),
      "Idempotency-Key": JSON.stringify(crypto.randomUUID()),
      ...(body ? { "Content-Type": "application/json" } : {}),
    },
    ...(body ? { body: JSON.stringify(body) } : {}),
  }));

  async function send() {
    if (busy) return;
    busy = true;
    failed = undefined;
    try {
      done({ result: "done", answer: await request(ctx, path, init) });
    } catch (error) {
      if (ctx.signal.aborted) return;
      const problem = error instanceof ProblemError ? error : undefined;
      const status = problem?.status ?? 0;
      if (status === 404) done({ result: "gone" });
      else if (status === 412) done({ result: "changed" });
      else if (signedOut(error)) failed = lost.out;
      else if (problem && status === 403) done({ result: "denied", problem });
      else failed = told?.[status] ?? lost.unknown;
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
      if (!open) done({ result: "cancelled" });
    }
  }
  {title}
  {description}
>
  {#if failed}
    <p role="alert">{failed}</p>
  {/if}
  {#snippet actions()}
    <Button
      disabled={busy}
      onclick={() => {
        done({ result: "cancelled" });
      }}
    >
      Cancel
    </Button>
    <Button
      variant={danger ? "danger" : "primary"}
      loading={busy}
      onclick={() => void send()}
    >
      {action}
    </Button>
  {/snippet}
</Dialog>

<style>
  p {
    margin: 0;
    color: var(--danger);
  }
</style>

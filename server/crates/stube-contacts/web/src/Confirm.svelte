<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, Dialog, unanswered } from "@stube/ui";
  import { tick, type Snippet } from "svelte";
  import {
    newKey,
    signedOut,
    type Key,
    type Outcome,
    type Schemas,
  } from "./api.ts";
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    request,
    title,
    description,
    action,
    danger = false,
    lost,
    told,
    refused,
    children,
    busy = $bindable(),
    unknown = $bindable(false),
    done,
  }: {
    ctx: ModuleContext;
    /** Does it, with the same key each time. */
    request: (key: Key) => Promise<Schemas["ContactMoved"] | undefined>;
    title: string;
    description: string;
    /** The words of the button that does it. */
    action: string;
    danger?: boolean;
    /** What to say without a sign-in, and when nobody knows whether it was done. */
    lost: { out: string; unknown: string };
    /** What to say for an answer of this kind. */
    told?: Record<number, string>;
    /**
     * For a request with fields: says what is wrong with them, unless a field does. The next
     * request is then a new one.
     */
    refused?: (problem: ProblemError) => string | undefined;
    /** The fields of the request. */
    children?: Snippet;
    /** The request was sent and is not answered yet. */
    busy: boolean;
    /** Nobody knows whether it was done. */
    unknown?: boolean;
    done: (outcome: Outcome) => void;
  } = $props();
  const t = texts();
  let failed = $state<string>();
  // One key for every attempt, so that a retry after a lost answer does it once.
  let key = newKey();
  let form = $state<HTMLFormElement>();

  async function send() {
    if (busy) return;
    busy = true;
    failed = undefined;
    try {
      const moved = await request(key);
      done({ result: "done", ...(moved && { moved }) });
    } catch (error) {
      if (ctx.signal.aborted) return;
      const problem = error instanceof ProblemError ? error : undefined;
      const status = problem?.status ?? 0;
      if (status === 404) done({ result: "gone" });
      else if (status === 412) done({ result: "changed" });
      else if (signedOut(error)) failed = lost.out;
      else if (problem && status === 403) done({ result: "denied", problem });
      else if (problem && refused && !unanswered(problem)) {
        key = newKey();
        unknown = false;
        failed = refused(problem);
      } else {
        unknown = !told?.[status];
        failed = told?.[status] ?? lost.unknown;
      }
    } finally {
      busy = false;
    }
    await tick();
    form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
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
  {#if children}
    <form
      bind:this={form}
      novalidate
      onsubmit={(event) => {
        event.preventDefault();
        void send();
      }}
    >
      {@render children()}
    </form>
  {/if}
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
      {unknown && !busy && children ? t.close : t.cancel}
    </Button>
    <Button
      variant={danger ? "danger" : "primary"}
      loading={busy}
      onclick={() => void send()}
    >
      {unknown && !busy && children ? t.tryAgain : action}
    </Button>
  {/snippet}
</Dialog>

<style>
  p {
    margin: 0;
    color: var(--danger);
  }
</style>

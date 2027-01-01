<script lang="ts">
  import { ProblemError } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import type { Outcome } from "./api.ts";
  import { newKey, type Key } from "./client.ts";
  import { texts } from "./texts/index.ts";

  let {
    title,
    description,
    action,
    danger = false,
    ask,
    unknown,
    conflict,
    full,
    busy = $bindable(),
    done,
  }: {
    title: string;
    description: string;
    /** The words of the button that does it. */
    action: string;
    danger?: boolean;
    /** Sends the request with the key. A moved event answers with its new ID. */
    ask: (key: Key) => Promise<{ data?: { id?: string } | undefined }>;
    /** What to say when nobody knows whether it was done. */
    unknown: string;
    /** What a 409 means. */
    conflict?: string;
    /** What a 507 means. */
    full?: string;
    /** The request was sent and is not answered yet. */
    busy: boolean;
    /**
     * `denied` carries the problem of an event or a calendar that is not there any more, and
     * `id` what a moved event is called now.
     */
    done: (
      result: Outcome,
      denied?: ProblemError,
      id?: string,
    ) => Promise<void>;
  } = $props();
  let failed = $state<string>();
  // One key for every attempt, so that a retry after a lost answer does it once.
  const key = newKey();

  async function send() {
    busy = true;
    failed = undefined;
    try {
      const { data } = await ask(key);
      void done("done", undefined, data?.id);
    } catch (error) {
      const problem = error instanceof ProblemError ? error : undefined;
      const status = problem?.status ?? 0;
      if (status === 412) void done("changed");
      else if ([401, 403, 404].includes(status)) void done("denied", problem);
      else if (status === 409 && conflict) failed = conflict;
      else if (status === 507 && full) failed = full;
      else
        failed =
          (status === 400 ? problem?.errors[0]?.detail : undefined) ?? unknown;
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
        void done("cancelled");
      }}
    >
      {texts().cancel}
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

<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import { albumLabels } from "./album-actions.ts";
  import { countAdded, leave, question, reach, type Reach } from "./leave.ts";
  import { callerId } from "./members.ts";

  /** "Leave album" for an album someone shared with the member, and the question it asks first. */
  let {
    api,
    signal,
    id,
    title,
    notShown = 0,
    behind = false,
    button = true,
    onleft,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** The global album id. */
    id: string;
    title: string;
    /** How many photos the member added that others do not see anyway. */
    notShown?: number | null | undefined;
    /** The album's owner left the household, so nobody can share it again. */
    behind?: boolean;
    /** Off where the page's menu asks for it instead. */
    button?: boolean;
    /** No share gives the member the album any more. */
    onleft: () => void;
  } = $props();

  let open = $state(false);
  let checking = $state(false);
  let leaving = $state(false);
  /** How the album reaches the member, once read; null while nothing was asked. */
  let asked = $state<Reach | null>(null);
  let notice = $state<string | null>(null);
  /** The photos others lose with the member. */
  let lost = $state<number | "some">(0);
  const me = callerId();
  const left = (): boolean => signal.aborted;

  const failed = (error: unknown): string =>
    error instanceof ProblemError ? error.title : "Could not leave the album. Try again.";

  export async function ask(): Promise<void> {
    if (checking) return;
    checking = true;
    notice = null;
    try {
      const found = await reach(api, id, signal);
      if (left()) return;
      if (found.own.length === 0 && found.household.length === 0) {
        // Nothing reaches the member any more: there is nothing left to leave.
        onleft();
        return;
      }
      const added = await countAdded(api, id, me, signal);
      if (left()) return;
      lost = added === "some" ? added : added - (notShown ?? 0);
      asked = found;
      open = true;
    } catch (error) {
      if (left()) return;
      notice = failed(error);
    } finally {
      checking = false;
    }
  }

  async function confirm(): Promise<void> {
    if (leaving || asked === null) return;
    leaving = true;
    notice = null;
    try {
      await leave(api, asked, signal);
      if (left()) return;
      open = false;
      onleft();
    } catch (error) {
      if (left()) return;
      notice = failed(error);
    } finally {
      leaving = false;
    }
  }
</script>

{#if button}<Button loading={checking} onclick={ask}>{albumLabels.leave}</Button>{/if}
{#if notice && !open}<p class="notice" role="alert">{notice}</p>{/if}

<Dialog bind:open title="Leave album" description={asked ? question(title, lost, behind) : undefined}>
  <div role="alert">{#if notice}<p class="notice">{notice}</p>{/if}</div>
  {#snippet actions()}
    <Button
      disabled={leaving}
      onclick={() => {
        open = false;
      }}>Cancel</Button
    >
    <Button variant="danger" loading={leaving} onclick={confirm}>Leave</Button>
  {/snippet}
</Dialog>

<style>
  .notice {
    margin: 0;
    color: var(--danger);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>

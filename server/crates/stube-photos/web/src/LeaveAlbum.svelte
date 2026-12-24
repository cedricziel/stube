<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import { cannotLeave, countAdded, leave, question, reach, type Reach } from "./leave.ts";
  import { callerId } from "./members.ts";

  /** "Leave album" for an album someone shared with the member, and the question it asks first. */
  let {
    api,
    signal,
    id,
    title,
    notShown = 0,
    onleft,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** The global album id. */
    id: string;
    title: string;
    /** How many photos the member added that others do not see anyway. */
    notShown?: number | null | undefined;
    /** The member no longer has the album through a share of their own. */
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

  async function ask(): Promise<void> {
    if (checking) return;
    checking = true;
    notice = null;
    try {
      const found = await reach(api, id, signal);
      if (left()) return;
      if (found.own.length === 0 && !found.others) {
        // Nothing reaches the member any more: there is nothing left to leave.
        onleft();
        return;
      }
      // With the household's share the member stays, and so do their photos.
      const added = found.others ? 0 : await countAdded(api, id, me, signal);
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
      await leave(api, asked.own, signal);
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

  const stays = $derived(asked !== null && asked.own.length === 0);
</script>

<Button loading={checking} onclick={ask}>Leave album</Button>
{#if notice && !open}<p class="notice" role="alert">{notice}</p>{/if}

<Dialog bind:open title="Leave album" description={asked ? (stays ? cannotLeave(title) : question(title, asked, lost)) : undefined}>
  <div role="alert">{#if notice}<p class="notice">{notice}</p>{/if}</div>
  {#snippet actions()}
    {#if stays}
      <Button
        variant="primary"
        onclick={() => {
          open = false;
        }}>Close</Button
      >
    {:else}
      <Button
        disabled={leaving}
        onclick={() => {
          open = false;
        }}>Cancel</Button
      >
      <Button variant="danger" loading={leaving} onclick={confirm}>Leave</Button>
    {/if}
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

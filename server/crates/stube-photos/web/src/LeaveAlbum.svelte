<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import { Button, Dialog, Spinner } from "@stube/ui";
  import { countAdded, leave, reach, type Reach } from "./leave.ts";
  import { albumPageTexts } from "./texts/album-en.ts";
  import { callerId } from "./members.ts";

  /** The question that "Leave album" asks first, for an album someone shared with the member. */
  const texts = albumPageTexts().leave;
  let {
    api,
    signal,
    id,
    title,
    notShown = 0,
    behind = false,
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
    error instanceof ProblemError ? error.title : texts.failed;

  export async function ask(): Promise<void> {
    // The page's menu asks, so the dialog is what says that an answer is on its way.
    open = true;
    if (checking) return;
    checking = true;
    notice = null;
    asked = null;
    const cancelled = () => !open;
    try {
      const found = await reach(api, id, signal);
      if (left() || cancelled()) return;
      if (found.own.length === 0 && found.household.length === 0) {
        // Nothing reaches the member any more: there is nothing left to leave.
        open = false;
        onleft();
        return;
      }
      const added = await countAdded(api, id, me, signal);
      if (left() || cancelled()) return;
      lost = added === "some" ? added : added - (notShown ?? 0);
      asked = found;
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
      await leave(api, asked, signal, texts.failed);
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

{#if notice && !open}<p class="notice" role="alert">{notice}</p>{/if}

<Dialog
  bind:open
  title={texts.title}
  description={asked ? texts.question(title, lost, behind) : undefined}
>
  {#if checking}<Spinner label={texts.checking} />{/if}
  <div role="alert">
    {#if notice}<p class="notice">{notice}</p>{/if}
  </div>
  {#snippet actions()}
    <Button
      disabled={leaving}
      onclick={() => {
        open = false;
      }}
    >
      {texts.cancel}
    </Button>
    <Button
      variant="danger"
      disabled={asked === null}
      loading={leaving}
      onclick={confirm}
    >
      {texts.confirm}
    </Button>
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

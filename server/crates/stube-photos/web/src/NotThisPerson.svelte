<script lang="ts">
  import { untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { Button, Dialog, Icon } from "@stube/ui";
  import { retriesWithSameKey } from "./albums.ts";
  import { isProblem, takeOff } from "./people.ts";
  import { peopleTexts } from "./texts/people-en.ts";

  /** Asks whether photos show somebody else, and takes the person off them. */
  let {
    open = $bindable(false),
    api,
    signal,
    person,
    assets,
    ondone,
  }: {
    open?: boolean;
    api: ApiAccess;
    signal: AbortSignal;
    /** The global id of the person. */
    person: string;
    /** The global ids of the photos. */
    assets: readonly string[];
    /** The photos are no longer of this person, and the question is closed. */
    ondone: (message: string) => void;
  } = $props();

  const all = peopleTexts();
  const texts = all.notThem;
  let saving = $state(false);
  let message: string | null = $state(null);
  /** The same while an answer is missing. */
  let key = "";

  $effect(() => {
    if (!open) return;
    untrack(() => {
      key = crypto.randomUUID();
      message = null;
    });
  });

  async function confirm(): Promise<void> {
    if (saving) return;
    saving = true;
    message = null;
    try {
      await takeOff(api, person, assets, key, signal);
      open = false;
      ondone(texts.done(assets.length));
    } catch (error) {
      if (signal.aborted) return;
      if (!retriesWithSameKey(error)) key = crypto.randomUUID();
      message = isProblem(error, 404) ? all.name.gone : texts.failed;
    } finally {
      saving = false;
    }
  }
</script>

<Dialog
  bind:open
  title={texts.title(assets.length)}
  description={texts.about(assets.length)}
  locked={saving}
>
  <div role="alert">
    {#if message}<p><Icon name="error" size="sm" />{message}</p>{/if}
  </div>
  {#snippet actions()}
    <Button
      disabled={saving}
      onclick={() => {
        open = false;
      }}
    >
      {texts.cancel}
    </Button>
    <Button variant="primary" loading={saving} onclick={confirm}>
      {message ? texts.again : texts.confirm}
    </Button>
  {/snippet}
</Dialog>

<style>
  p {
    display: flex;
    gap: var(--space-1);
    align-items: center;
    margin: 0;
    color: var(--danger);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>

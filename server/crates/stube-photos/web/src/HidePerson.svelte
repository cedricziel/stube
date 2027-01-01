<script lang="ts">
  import { untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { Button, Dialog, Icon } from "@stube/ui";
  import { retriesWithSameKey } from "./albums.ts";
  import { hidePerson, isProblem, type Person, type Reread } from "./people.ts";
  import { peopleTexts } from "./texts/people-en.ts";

  /** Asks before a person leaves the People screen of the household, or comes back to it. */
  let {
    open = $bindable(false),
    api,
    signal,
    person,
    ondone,
    onrefresh,
  }: {
    open?: boolean;
    api: ApiAccess;
    signal: AbortSignal;
    /** The person as last read; the change is held against its `revision`. */
    person: Person;
    ondone: (saved: Person) => void;
    /** Reads the person again after somebody else changed them. */
    onrefresh: () => Promise<Reread>;
  } = $props();

  const all = peopleTexts();
  /** What was asked when the question opened; the person can change under it. */
  let hide = $state(true);
  const texts = $derived(hide ? all.hide : all.show);
  let saving = $state(false);
  let message: string | null = $state(null);
  /** The person is not there any more, so asking again helps nobody. */
  let gone = $state(false);
  /** The request whose answer is missing. */
  let sent: { readonly person: Person; readonly key: string } | null = null;

  $effect(() => {
    if (!open) return;
    untrack(() => {
      hide = !person.hidden;
      sent = null;
      message = null;
      gone = false;
    });
  });

  async function confirm(): Promise<void> {
    if (saving) return;
    saving = true;
    message = null;
    sent ??= { person, key: crypto.randomUUID() };
    try {
      const saved = await hidePerson(api, sent.person, hide, sent.key, signal);
      open = false;
      ondone(saved);
    } catch (error) {
      if (signal.aborted) return;
      if (!retriesWithSameKey(error)) sent = null;
      gone =
        isProblem(error, 404) ||
        (isProblem(error, 412) && (await onrefresh()) === "gone");
      message = gone ? all.name.gone : all.notThem.failed;
    } finally {
      saving = false;
    }
  }
</script>

<Dialog bind:open title={texts.title} description={texts.about} locked={saving}>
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
      {gone ? all.close : all.notThem.cancel}
    </Button>
    {#if !gone}<Button variant="primary" loading={saving} onclick={confirm}>
        {message ? all.notThem.again : texts.confirm}
      </Button>{/if}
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

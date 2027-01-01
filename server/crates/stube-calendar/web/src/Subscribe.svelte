<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, type Swatch } from "@stube/ui";
  import { onMount, tick, untrack } from "svelte";
  import type { Calendar } from "./api.ts";
  import { attempt, KeyedSave } from "./attempt.svelte.ts";
  import { clientOf, newKey } from "./client.ts";
  import type { SubscribeOutcome } from "./subscribe.ts";
  import AddressField from "./AddressField.svelte";
  import NameColour from "./NameColour.svelte";
  import { colourChoices, freeColour } from "./naming.ts";
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    places,
    member,
    token,
    outcome,
  }: {
    ctx: ModuleContext;
    /** The calendars of this person, to start with a colour that none of them has. */
    places: Calendar[];
    /** A guest cannot subscribe and is told so. */
    member: boolean;
    /** Which open form this one is. */
    token: number;
    /** Every ending of this form, including answers that arrive after it is gone. */
    outcome: (result: SubscribeOutcome, token: number) => void;
  } = $props();

  const t = texts();
  const w = t.subscription.newAddress;
  const s = t.subscription.subscribe;
  const id = $props.id();
  /** This form's own token, fixed when it mounted. */
  const mine = untrack(() => token);
  const save = new KeyedSave<Calendar>();
  let address = $state("");
  let name = $state("");
  let colour = $state<Swatch | "calendar">(
    untrack(() => freeColour(places) ?? "teal"),
  );
  let invalid = $state<string>();
  let nameError = $state<string>();
  let form = $state<HTMLFormElement>();
  let heading = $state<HTMLElement>();
  const locked = $derived(save.locked);
  const options = $derived(colourChoices(t, undefined, false));

  onMount(() => heading?.focus());

  function close() {
    address = "";
    outcome({ kind: "closed" }, mine);
  }

  function prepare() {
    const header = newKey();
    const body = {
      address,
      name,
      ...(colour === "calendar" ? {} : { colour }),
    };
    const send = async (): Promise<Calendar> =>
      (
        await clientOf(ctx).POST("/api/calendar/v1/subscriptions", {
          params: { header },
          body,
        })
      ).data;
    return { started: Date.now(), send };
  }

  async function submit() {
    save.failed = undefined;
    invalid = undefined;
    nameError = undefined;
    if (!name.trim()) {
      nameError = t.naming.nameMissing;
      await showInvalid();
      return;
    }
    await attempt(save, {
      aborted: () => ctx.signal.aborted,
      before: () => {
        invalid = undefined;
        nameError = undefined;
      },
      prepare,
      done: (saved) => {
        address = "";
        outcome({ kind: "saved", calendar: saved }, mine);
      },
      invalid: (pointer) => {
        if (pointer === "/name") nameError = s.nameInvalid;
        else if (pointer === "/address") invalid = w.invalid;
        else save.failed = s.check;
        outcome({ kind: "invalid", pointer }, mine);
      },
      limited: (wait, problem) => {
        save.failed =
          wait !== undefined
            ? t.subscription.rateLimited(wait)
            : (problem.detail ?? problem.title);
        outcome(
          {
            kind: "limited",
            wait,
            problem,
            uncertain: save.unconfirmed !== undefined,
          },
          mine,
        );
      },
      full: () => {
        save.failed = s.full;
        outcome({ kind: "full" }, mine);
      },
      refused: (detail) => {
        save.failed = s.check;
        outcome({ kind: "refused", detail }, mine);
      },
      signedOut: () => {
        save.failed = s.signedOut;
        outcome({ kind: "signedOut" }, mine);
      },
      denied: (problem) => {
        address = "";
        outcome({ kind: "denied", problem }, mine);
      },
      lost: () => {
        save.failed = s.unknown;
        outcome({ kind: "lost" }, mine);
      },
      tooOld: () => {
        save.failed = s.tooOld;
        outcome({ kind: "tooOld" }, mine);
      },
    });
    await showInvalid();
  }

  async function showInvalid() {
    await tick();
    form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  }
</script>

<div class="subscribe" data-subscribe-page>
  {#if !member}
    <h2 id="{id}-title" bind:this={heading} tabindex="-1">{s.title}</h2>
    <p>{s.guest}</p>
    <div class="actions">
      <Button onclick={close}>{s.back}</Button>
    </div>
  {:else}
    <form
      bind:this={form}
      novalidate
      aria-labelledby="{id}-title"
      onsubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      <div class="about">
        <h2 id="{id}-title" bind:this={heading} tabindex="-1">{s.title}</h2>
        <p>{s.about}</p>
        <p>{s.secret}</p>
      </div>
      <fieldset disabled={locked}>
        <AddressField bind:value={address} error={invalid} disabled={locked} />
        <NameColour
          bind:name
          bind:colour
          {options}
          disabled={locked}
          {nameError}
        />
      </fieldset>
      {#if save.failed}
        <p role="alert" class="failed">{save.failed}</p>
      {/if}
      <div class="actions">
        <Button type="submit" variant="primary" loading={save.busy}>
          {save.unconfirmed && !save.busy ? t.tryAgain : s.save}
        </Button>
        <Button disabled={save.busy} onclick={close}>
          {save.unconfirmed && !save.busy ? t.close : t.cancel}
        </Button>
      </div>
    </form>
  {/if}
</div>

<style>
  .subscribe,
  form {
    display: grid;
    gap: var(--space-4);
    max-width: 34rem;
    margin-inline: auto;
  }
  .about {
    display: grid;
    gap: var(--space-1);
  }
  h2,
  p {
    margin: 0;
  }
  h2 {
    font: var(--type-title);
    overflow-wrap: anywhere;
  }
  h2:focus {
    outline: none;
  }
  .about p {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  fieldset {
    display: grid;
    gap: var(--space-4);
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  .failed {
    color: var(--danger);
  }
</style>

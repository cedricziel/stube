<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    Dialog,
    RadioGroup,
    swatches,
    TextField,
    tooOldToRepeat,
    unanswered,
    type Swatch,
  } from "@stube/ui";
  import { tick, untrack } from "svelte";
  import { request, signedOut, type Calendar } from "./api.ts";

  let {
    ctx,
    places,
    calendar,
    own = false,
    done,
  }: {
    ctx: ModuleContext;
    /** The calendars of this person, to start with a colour that none of them has. */
    places: Calendar[];
    /** The calendar to rename or recolour. Without it a new one is added. */
    calendar?: Calendar | undefined;
    /** Only the colour, and only for this person. */
    own?: boolean;
    /** `problem` ended the access to the calendar, or to all of them. */
    done: (saved?: Calendar, problem?: ProblemError) => void;
  } = $props();

  const free = () =>
    swatches.find((name) => places.every(({ colour }) => colour !== name));
  let name = $state(untrack(() => calendar?.name ?? ""));
  /** The colour that the calendar has for everyone who chose none. */
  const theirs = untrack(() => calendar?.calendar_colour ?? calendar?.colour);
  const cased = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);
  /** `calendar`: whatever colour the calendar has, also when its owner changes it. */
  let colour = $state<Swatch | "calendar">(
    untrack(() =>
      own
        ? calendar?.calendar_colour
          ? calendar.colour
          : "calendar"
        : (theirs ?? free() ?? "teal"),
    ),
  );
  const options = [
    ...(untrack(() => own) && theirs
      ? [
          {
            value: "calendar" as const,
            label: `Calendar’s own (${cased(theirs)})`,
            swatch: theirs,
          },
        ]
      : []),
    ...swatches.map((value) => ({ value, label: cased(value), swatch: value })),
  ];
  let busy = $state(false);
  let refused = $state.raw<ProblemError>();
  let failed = $state<string>();
  /** A request that may have arrived. It is only sent again as it was. */
  let unconfirmed = $state.raw<{ init: RequestInit; started: number }>();
  let form = $state<HTMLFormElement>();
  const locked = $derived(busy || unconfirmed !== undefined);
  const title = $derived(
    !calendar
      ? "New calendar"
      : own
        ? `Your colour for “${calendar.name}”`
        : `Change “${calendar.name}”`,
  );

  const prepare = () => ({
    started: Date.now(),
    init: {
      method: calendar ? "PATCH" : "POST",
      headers: {
        "Content-Type": "application/json",
        "Idempotency-Key": JSON.stringify(crypto.randomUUID()),
      },
      // A colour for everyone ends this person's own, so it is sent only when it changed.
      body: JSON.stringify(
        own
          ? { colour: colour === "calendar" ? null : colour }
          : colour === theirs
            ? { name }
            : { name, colour },
      ),
    },
  });

  async function save() {
    if (busy) return;
    failed = undefined;
    refused = undefined;
    if (unconfirmed && tooOldToRepeat(unconfirmed.started)) {
      unconfirmed = undefined;
      failed =
        "This save is too old to repeat, and may have worked. Look at your calendars before you save again.";
      return;
    }
    const sent = (unconfirmed ??= prepare());
    busy = true;
    try {
      const path = "/api/calendar/v1/calendars";
      const answer = await request(
        ctx,
        calendar
          ? `${path}/${calendar.id.slice(-36)}${own ? "/display" : ""}`
          : path,
        sent.init,
      );
      done((await answer.json()) as Calendar);
    } catch (error) {
      if (ctx.signal.aborted) return;
      const problem = error instanceof ProblemError ? error : undefined;
      if (signedOut(error)) {
        failed =
          "You are signed out, so nothing can be saved here. Reload the page and sign in again.";
      } else if (problem && [401, 403, 404].includes(problem.status))
        done(undefined, problem);
      else if (problem && !unanswered(problem)) {
        unconfirmed = undefined;
        refused = problem;
        if (!problem.errors.some(({ pointer }) => pointer === "/name"))
          failed =
            problem.errors[0]?.detail ?? problem.detail ?? problem.title;
      } else
        failed = calendar
          ? "Could not confirm the save. The change may already be made. Try again: it is made only once."
          : "Could not confirm the save. The calendar may already be there. Try again: it is added only once.";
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
      if (!open) done();
    }
  }
  {title}
  description={own
    ? "Only you see it in this colour, on all your devices. Nobody else sees a change."
    : calendar
    ? "Its events stay as they are."
    : "Only you see this calendar and what is in it. You can share it afterwards."}
>
  <form
    bind:this={form}
    novalidate
    onsubmit={(event) => {
      event.preventDefault();
      void save();
    }}
  >
    <fieldset disabled={locked}>
      {#if !own}<TextField
        label="Name"
        bind:value={name}
        maxlength={60}
        autocomplete="off"
        pointer="/name"
        problem={refused}
      />{/if}
      <RadioGroup
        legend="Colour"
        variant="chips"
        {options}
        bind:value={colour}
      />
    </fieldset>
    {#if failed}<p role="alert">{failed}</p>{/if}
  </form>
  {#snippet actions()}
    <Button
      disabled={busy}
      onclick={() => {
        done();
      }}
    >
      {unconfirmed && !busy ? "Close" : "Cancel"}
    </Button>
    <Button variant="primary" loading={busy} onclick={() => void save()}>
      {unconfirmed && !busy ? "Try again" : calendar ? "Save" : "Add calendar"}
    </Button>
  {/snippet}
</Dialog>

<style>
  form,
  fieldset {
    display: grid;
    gap: var(--space-4);
    min-width: 0;
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
  }
  p {
    margin: 0;
    color: var(--danger);
  }
</style>

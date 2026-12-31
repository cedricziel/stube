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
  import { signedOut, type Calendar } from "./api.ts";
  import { clientOf, local, newKey } from "./client.ts";
  import { texts } from "./texts/index.ts";

  const t = texts();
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
            label: t.naming.own(t.naming.colours[theirs]),
            swatch: theirs,
          },
        ]
      : []),
    ...swatches.map((value) => ({ value, label: t.naming.colours[value], swatch: value })),
  ];
  let busy = $state(false);
  let refused = $state.raw<ProblemError>();
  let failed = $state<string>();
  /** A request that may have arrived. It is only sent again as it was. */
  let unconfirmed = $state.raw<ReturnType<typeof prepare>>();
  let form = $state<HTMLFormElement>();
  let missing = $state<string>();
  const locked = $derived(busy || unconfirmed !== undefined);
  const title = $derived(
    !calendar
      ? t.naming.new
      : own
        ? t.naming.yours(calendar.name)
        : t.naming.change(calendar.name),
  );

  function prepare() {
    const header = newKey();
    const client = clientOf(ctx);
    const id = calendar && local(calendar.id);
    // A colour for everyone ends this person's own, so it is sent only when it changed.
    const body = colour === theirs || colour === "calendar" ? { name } : { name, colour };
    const send = async (): Promise<Calendar> => {
      if (!id) return (await client.POST("/api/calendar/v1/calendars", { params: { header }, body })).data;
      const params = { path: { id }, header };
      if (!own) return (await client.PATCH("/api/calendar/v1/calendars/{id}", { params, body })).data;
      const mine = { colour: colour === "calendar" ? null : colour };
      return (await client.PATCH("/api/calendar/v1/calendars/{id}/display", { params, body: mine })).data;
    };
    return { started: Date.now(), send };
  }

  async function save() {
    if (busy) return;
    failed = undefined;
    refused = undefined;
    missing = !own && !name.trim() ? t.naming.nameMissing : undefined;
    if (missing) return showInvalid();
    if (unconfirmed && tooOldToRepeat(unconfirmed.started)) {
      unconfirmed = undefined;
      failed =
        t.naming.tooOld;
      return;
    }
    const sent = (unconfirmed ??= prepare());
    busy = true;
    try {
      done(await sent.send());
    } catch (error) {
      if (ctx.signal.aborted) return;
      const problem = error instanceof ProblemError ? error : undefined;
      if (signedOut(error)) {
        failed =
          t.naming.signedOut;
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
          ? t.naming.changeUnknown
          : t.naming.addUnknown;
    } finally {
      busy = false;
    }
    await showInvalid();
  }

  async function showInvalid() {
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
    ? t.naming.aboutYours
    : calendar
    ? t.naming.aboutChange
    : t.naming.aboutNew}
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
        label={t.naming.name}
        bind:value={name}
        maxlength={60}
        autocomplete="off"
        error={missing}
        pointer="/name"
        problem={refused}
      />{/if}
      <RadioGroup
        legend={t.naming.colour}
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
      {unconfirmed && !busy ? t.close : t.cancel}
    </Button>
    <Button variant="primary" loading={busy} onclick={() => void save()}>
      {unconfirmed && !busy ? t.tryAgain : calendar ? t.naming.save : t.naming.add}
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

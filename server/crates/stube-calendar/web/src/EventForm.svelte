<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, Checkbox, Select, TextField } from "@stube/ui";
  import { onMount, tick, untrack } from "svelte";
  import { base, request } from "./agenda.ts";
  import {
    check,
    chosenDays,
    emptyDraft,
    fieldsOf,
    missingDates,
    movedTo,
    weekday,
    weekdays,
    type Problems,
    type Result,
    type Weekday,
  } from "./form.ts";
  import { dateFormat, weekStart } from "./month.ts";

  let {
    ctx,
    day,
    zone,
    done,
  }: {
    ctx: ModuleContext;
    /** The day that a new event starts on. */
    day: string;
    /** The time zone of this device. */
    zone: string;
    /** `saved` names the day to show, `denied` the problem that ended the access. */
    done: (result: Result, about?: string | ProblemError) => void;
  } = $props();

  let draft = $state(untrack(() => emptyDraft(day, zone)));
  let problems = $state.raw<Problems>({});
  /** The server's answer to a save that it refused. */
  let refused = $state.raw<ProblemError>();
  let choosingZone = $state(false);
  let sending = $state(false);
  let failed = $state(false);
  /** A request that may have arrived. It is only sent again as it was. */
  let unconfirmed = $state.raw<RequestInit>();
  let form = $state<HTMLFormElement>();

  const locale = $derived(ctx.session.locale);
  const locked = $derived(sending || unconfirmed !== undefined);
  const repeats = $derived(
    draft.repeat !== "never" && draft.repeat !== "custom",
  );
  const named = $derived(dateFormat(locale, { weekday: "long" }));
  /** The days of the week, first the one that weeks start with here. */
  const week = $derived.by(() => {
    const first = (weekStart(locale) + 6) % 7;
    return [...weekdays.slice(first), ...weekdays.slice(0, first)].map(
      (value) => ({
        value,
        // 2027-03-01 is a Monday.
        label: named(`2027-03-0${String(weekdays.indexOf(value) + 1)}`),
      }),
    );
  });
  const zones = $derived(
    [
      ...new Set([
        ...(draft.zone ? [draft.zone] : []),
        zone,
        "UTC",
        ...Intl.supportedValuesOf("timeZone"),
      ]),
    ]
      .sort()
      .map((value) => ({ value, label: value.replaceAll("_", " ") })),
  );
  const units = {
    daily: "days",
    weekly: "weeks",
    monthly: "months",
    yearly: "years",
  };

  onMount(() => {
    form?.querySelector("input")?.focus();
  });

  function toggle(day: Weekday, chosen: boolean) {
    const others = chosenDays(draft).filter((other) => other !== day);
    draft.weekdays = chosen ? [...others, day] : others;
  }

  /** Where the server says that something is wrong, by the field that shows it. */
  const pointers: Record<keyof Problems, string> = {
    title: "/title",
    start: "/start",
    end: "/end",
    interval: "/repeat/interval",
    until: "/repeat/until",
    count: "/repeat/count",
  };
  function refusal(answer: ProblemError) {
    const found: Problems = {};
    let known = answer.errors.length > 0;
    for (const { pointer, detail } of answer.errors) {
      const field = (Object.keys(pointers) as (keyof Problems)[]).find(
        (field) => pointers[field] === pointer,
      );
      if (field) found[field] = detail;
      else known = false;
    }
    problems = found;
    refused = known ? undefined : answer;
  }

  async function showProblem() {
    await tick();
    const wrong = form?.querySelector<HTMLElement>('[aria-invalid="true"]');
    (wrong ?? form?.querySelector<HTMLElement>('[role="alert"]'))?.focus();
  }

  async function calendar() {
    const answer = await request(ctx, "/api/calendar/v1/calendars");
    const { items } = (await answer.json()) as {
      items: { id: string; kind: string }[];
    };
    return items.find(({ kind }) => kind === "shared")?.id;
  }

  async function save() {
    if (sending) return;
    failed = false;
    refused = undefined;
    if (!unconfirmed) {
      problems = check(draft);
      if (Object.keys(problems).length) return void showProblem();
    }
    sending = true;
    let sent = unconfirmed;
    try {
      sent ??= {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "Idempotency-Key": JSON.stringify(crypto.randomUUID()),
        },
        body: JSON.stringify({
          calendar: await calendar(),
          ...fieldsOf(draft),
        }),
      };
      const init = sent;
      unconfirmed = init;
      await request(ctx, base, init);
      done("saved", draft.startDay);
    } catch (error) {
      if (ctx.signal.aborted) return;
      const status = error instanceof ProblemError ? error.status : 0;
      if (error instanceof ProblemError && [401, 403, 404].includes(status))
        done("denied", error);
      else if (
        error instanceof ProblemError &&
        // A full calendar is an answer too. 409: the first request still runs.
        ((status < 500 && status !== 409) || status === 507)
      ) {
        unconfirmed = undefined;
        refusal(error);
        void showProblem();
      } else {
        failed = true;
        void showProblem();
      }
    } finally {
      sending = false;
    }
  }
</script>

<form
  bind:this={form}
  novalidate
  aria-labelledby="event-form-title"
  onsubmit={(event) => {
    event.preventDefault();
    void save();
  }}
>
  <h2 id="event-form-title">New event</h2>
  <fieldset disabled={locked}>
    <TextField
      label="Title"
      bind:value={draft.title}
      required
      maxlength={255}
      autocomplete="off"
      error={problems.title}
    />
    <Checkbox label="All day" bind:checked={draft.allDay} disabled={locked} />
    <div class="moment">
      <TextField
        label={draft.allDay ? "First day" : "Starts on"}
        type="date"
        min="1800-01-01"
        max="2200-12-31"
        required
        bind:value={
          () => draft.startDay,
          (day) => (draft = movedTo(draft, day, draft.startTime))
        }
        error={problems.start}
      />
      {#if !draft.allDay}
        <TextField
          label="Starts at"
          type="time"
          required
          bind:value={
            () => draft.startTime,
            (time) => (draft = movedTo(draft, draft.startDay, time))
          }
        />
      {/if}
    </div>
    <div class="moment">
      <TextField
        label={draft.allDay ? "Last day" : "Ends on"}
        type="date"
        min="1800-01-01"
        max="2200-12-31"
        required
        bind:value={draft.endDay}
        error={problems.end}
      />
      {#if !draft.allDay}
        <TextField
          label="Ends at"
          type="time"
          required
          bind:value={draft.endTime}
        />
      {/if}
    </div>
    {#if !draft.allDay}
      {#if choosingZone}
        <Select
          label="Time zone"
          options={zones}
          disabled={locked}
          bind:value={
            () => draft.zone,
            (zone) => {
              draft.zone = zone;
              draft.endZone = zone;
            }
          }
        />
      {:else}
        <p class="zone">
          <span>{(draft.zone ?? "Local time").replaceAll("_", " ")} time</span>
          <Button
            variant="quiet"
            size="sm"
            onclick={() => (choosingZone = true)}
          >
            Change time zone
          </Button>
        </p>
      {/if}
    {/if}
    <Select
      label="Repeats"
      disabled={locked}
      options={[
        { value: "never", label: "Does not repeat" },
        { value: "daily", label: "Every day" },
        { value: "weekly", label: "Every week" },
        { value: "monthly", label: "Every month" },
        { value: "yearly", label: "Every year" },
      ]}
      bind:value={draft.repeat}
    />
    {#if repeats}
      <div class="repeat">
        <TextField
          label={`Every how many ${units[draft.repeat as keyof typeof units]}`}
          inputmode="numeric"
          bind:value={draft.interval}
          error={problems.interval}
          description={missingDates(draft)}
        />
        {#if draft.repeat === "weekly"}
          <fieldset class="week">
            <legend>On these days</legend>
            {#each week as { value, label } (value)}
              {@const starts = value === weekday(draft.startDay)}
              <Checkbox
                {label}
                checked={chosenDays(draft).includes(value)}
                disabled={locked || starts}
                onchange={(chosen: boolean) => {
                  toggle(value, chosen);
                }}
              />
            {/each}
          </fieldset>
        {/if}
        <Select
          label="Stops"
          disabled={locked}
          options={[
            { value: "never", label: "Never" },
            { value: "until", label: "After a date" },
            { value: "count", label: "After a number of times" },
          ]}
          bind:value={draft.ends}
        />
        {#if draft.ends === "until"}
          <TextField
            label="Last possible day"
            type="date"
            min={draft.startDay}
            max="2200-12-31"
            required
            bind:value={draft.until}
            error={problems.until}
          />
        {:else if draft.ends === "count"}
          <TextField
            label="How many times"
            inputmode="numeric"
            required
            bind:value={draft.count}
            error={problems.count}
          />
        {/if}
      </div>
    {/if}
    <TextField
      label="Place"
      bind:value={draft.location}
      maxlength={1000}
      autocomplete="off"
    />
    <TextField
      label="Notes"
      rows={4}
      bind:value={draft.notes}
      maxlength={20000}
    />
  </fieldset>
  <div class="end">
    {#if refused !== undefined || failed}
      <p role="alert" class="failed" tabindex="-1">
        {#if refused}
          {refused.message}. {refused.detail ?? "Nothing was saved."}
        {:else if unconfirmed}
          Could not confirm the save. The event may already be in the calendar.
          Try again: it is added only once.
        {:else}
          Could not save. Check your connection and try again.
        {/if}
      </p>
    {/if}
    <p class="audience">
      Everyone in your household except guests can see and change this event.
    </p>
    <div class="actions">
      <Button type="submit" variant="primary" loading={sending}>
        {unconfirmed && !sending ? "Try again" : "Save"}
      </Button>
      <Button
        disabled={sending}
        onclick={() => {
          done("closed");
        }}
      >
        {unconfirmed && !sending ? "Close" : "Cancel"}
      </Button>
    </div>
  </div>
</form>

<style>
  form {
    display: grid;
    gap: var(--space-4);
    max-width: 34rem;
    margin-inline: auto;
  }
  h2,
  p {
    margin: 0;
  }
  h2 {
    font: var(--type-title);
  }
  fieldset {
    display: grid;
    gap: var(--space-4);
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  .moment {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(9rem, 100%), 1fr));
    align-items: start;
    gap: var(--space-3);
  }
  .zone {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }
  .zone,
  .audience {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .repeat {
    display: grid;
    gap: var(--space-4);
    padding-inline-start: var(--space-4);
    border-inline-start: 2px solid var(--line);
  }
  .week {
    grid-template-columns: repeat(auto-fit, minmax(min(8rem, 100%), 1fr));
    gap: var(--space-2);
  }
  legend {
    margin-bottom: var(--space-1);
    padding: 0;
    font: var(--type-label);
  }
  .end {
    display: grid;
    gap: var(--space-3);
    padding-top: var(--space-4);
    border-top: 1px solid var(--line);
  }
  .failed {
    color: var(--danger);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
</style>

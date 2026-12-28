<script lang="ts">
  import { Checkbox, Select, TextField } from "@stube/ui";
  import {
    chosenDays,
    missingDates,
    onDay,
    units,
    weekday,
    weekdays,
    type Draft,
    type Problems,
    type Weekday,
  } from "./form.ts";
  import { dateFormat, weekStart } from "./month.ts";

  let {
    draft = $bindable(),
    problems,
    locked,
    locale,
    custom,
  }: {
    draft: Draft;
    problems: Problems;
    locked: boolean;
    locale: string;
    /** The event repeats by a rule that this form cannot show. */
    custom: boolean;
  } = $props();

  const named = $derived(dateFormat(locale, { weekday: "long" }));
  /** The days of the week, first the one that weeks start with here. */
  const week = $derived.by(() => {
    const first = (weekStart(locale) + 6) % 7;
    return [...weekdays.slice(first), ...weekdays.slice(0, first)].map(
      (value) => ({ value, label: named(onDay(value)) }),
    );
  });

  function toggle(day: Weekday, chosen: boolean) {
    const others = chosenDays(draft).filter((other) => other !== day);
    draft.weekdays = chosen ? [...others, day] : others;
  }
</script>

<Select
  label="Repeats"
  disabled={locked}
  options={[
    ...(custom
      ? [{ value: "custom" as const, label: "By its own rule, as before" }]
      : []),
    { value: "never", label: "Does not repeat" },
    { value: "daily", label: "Every day" },
    { value: "weekly", label: "Every week" },
    { value: "monthly", label: "Every month" },
    { value: "yearly", label: "Every year" },
  ]}
  bind:value={draft.repeat}
  error={problems.repeat}
/>
{#if draft.repeat !== "never" && draft.repeat !== "custom"}
  <div class="repeat">
    <TextField
      label={`Every how many ${units[draft.repeat]}`}
      inputmode="numeric"
      bind:value={draft.interval}
      error={problems.interval}
      description={missingDates(draft)}
    />
    {#if draft.repeat === "weekly"}
      <fieldset>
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

<style>
  .repeat {
    display: grid;
    gap: var(--space-4);
    padding-inline-start: var(--space-4);
    border-inline-start: 2px solid var(--line);
  }
  fieldset {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(8rem, 100%), 1fr));
    gap: var(--space-2);
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  legend {
    margin-bottom: var(--space-1);
    padding: 0;
    font: var(--type-label);
  }
</style>

<script lang="ts">
  import { Button, Select, TextField } from "@stube/ui";
  import { untrack } from "svelte";
  import type { Pickup } from "./agenda.ts";
  import { move, create, options } from "./write.ts";
  let {
    day,
    selected,
    submit: save,
    cancel,
  }: {
    /** The day that a new event starts on. */
    day: string;
    selected: Pickup | undefined;
    submit: (value: ReturnType<typeof create> & { date: string }) => void;
    cancel: () => void;
  } = $props();
  const edit = untrack(() => selected?.edit);
  let title = $state("");
  let date = $state(untrack(() => edit?.date ?? day));
  let start = $state(edit?.start ?? "09:00");
  let end = $state(edit?.end ?? "09:30");
  let count = $state("3");
  const local = Intl.DateTimeFormat().resolvedOptions().timeZone;
  let zone = $state(options.find((o) => o.value === local)?.value ?? "UTC");
  const pattern = "([01][0-9]|2[0-3]):[0-5][0-9]";
  let reversed = $state(false);
  function submit(change: ReturnType<typeof create>) {
    reversed = !change.positiveDuration;
    if (!reversed) save({ ...change, date });
  }
</script>

<form
  oninput={() => (reversed = false)}
  onsubmit={(event) => {
    event.preventDefault();
    if (edit && end > start) submit(move(edit, date, start, end));
    else if (title.trim() && end > start)
      submit(create(title, zone, date, start, end, count));
  }}
>
  <p>All household members except guests can see and edit this weekly event.</p>
  {#if edit}<strong>{selected?.title}</strong>
    <p>Time zone · {edit.zone}</p>{:else}
    <TextField label="Title" bind:value={title} required maxlength={120} />{/if}
  <TextField
    label="Date"
    type="date"
    min="2008-01-01"
    max="2099-12-31"
    bind:value={date}
    required
  />
  {#if !edit}<Select label="Time zone" {options} bind:value={zone} />{/if}
  <TextField label="Start (HH:MM)" bind:value={start} {pattern} required />
  <TextField
    label="End (HH:MM)"
    bind:value={end}
    {pattern}
    required
    error={end <= start
      ? "Enter a later time on the same day."
      : reversed
        ? "Choose a later end time to account for the clock change."
        : undefined}
  />
  {#if !edit}<TextField
      label="Occurrences"
      bind:value={count}
      inputmode="numeric"
      pattern="([2-9]|[1-4][0-9]|5[0-2])"
      description="Every week, 2 to 52 times"
      required
    />
  {/if}<Button
    type="submit"
    variant="primary"
    disabled={(!edit && !title.trim()) || end <= start}
  >
    {edit ? "Move this occurrence" : "Share with household"}
  </Button>
  <Button onclick={cancel}>Cancel</Button>
</form>

<style>
  form {
    display: grid;
    gap: var(--space-3);
  }
</style>

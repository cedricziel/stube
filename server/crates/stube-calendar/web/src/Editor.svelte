<script lang="ts">
  import { Button, TextField } from "@stube/ui";
  import { untrack } from "svelte";
  import type { Pickup } from "./agenda.ts";
  import { move } from "./write.ts";
  let {
    selected,
    submit: save,
    cancel,
  }: {
    selected: Pickup;
    submit: (value: ReturnType<typeof move> & { date: string }) => void;
    cancel: () => void;
  } = $props();
  const edit = untrack(() => selected.edit);
  let date = $state(edit?.date ?? "");
  let start = $state(edit?.start ?? "");
  let end = $state(edit?.end ?? "");
  const pattern = "([01][0-9]|2[0-3]):[0-5][0-9]";
  let reversed = $state(false);
  function submit() {
    if (!edit || end <= start) return;
    const change = move(edit, date, start, end);
    reversed = !change.positiveDuration;
    if (!reversed) save({ ...change, date });
  }
</script>

<form
  oninput={() => (reversed = false)}
  onsubmit={(event) => {
    event.preventDefault();
    submit();
  }}
>
  <p>All household members except guests can see and edit this weekly event.</p>
  <strong>{selected.title}</strong>
  <p>Time zone · {edit?.zone}</p>
  <TextField
    label="Date"
    type="date"
    min="2008-01-01"
    max="2099-12-31"
    bind:value={date}
    required
  />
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
  <Button type="submit" variant="primary" disabled={end <= start}>
    Move this occurrence
  </Button>
  <Button onclick={cancel}>Cancel</Button>
</form>

<style>
  form {
    display: grid;
    gap: var(--space-3);
  }
</style>

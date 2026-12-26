<script lang="ts">
  import { Button, Select, TextField } from "@stube/ui";
  import { create, options } from "./write.ts";
  let {
    submit: save,
    cancel,
  }: {
    submit: (value: ReturnType<typeof create>) => void;
    cancel: () => void;
  } = $props();
  let title = $state("");
  let date = $state("");
  let start = $state("09:00");
  let end = $state("09:30");
  let count = $state("3");
  const local = Intl.DateTimeFormat().resolvedOptions().timeZone;
  let zone = $state(options.find((o) => o.value === local)?.value ?? "UTC");
  const pattern = "([01][0-9]|2[0-3]):[0-5][0-9]";
  let reversed = $state(false);
  function submit(change: ReturnType<typeof create>) {
    reversed = !change.positiveDuration;
    if (!reversed) save(change);
  }
</script>

<form
  oninput={() => (reversed = false)}
  onsubmit={(event) => {
    event.preventDefault();
    if (title.trim() && end > start)
      submit(create(title, zone, date, start, end, count));
  }}
>
  <p>All household members except guests can see and edit this weekly event.</p>
  <TextField label="Title" bind:value={title} required maxlength={120} />
  <TextField
    label="Date"
    type="date"
    min="2008-01-01"
    max="2099-12-31"
    bind:value={date}
    required
  />
  <Select label="Time zone" {options} bind:value={zone} />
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
  <TextField
    label="Occurrences"
    bind:value={count}
    inputmode="numeric"
    pattern="([2-9]|[1-4][0-9]|5[0-2])"
    description="Every week, 2 to 52 times"
    required
  />
  <Button
    type="submit"
    variant="primary"
    disabled={!title.trim() || end <= start}
  >
    Share with household
  </Button>
  <Button onclick={cancel}>Cancel</Button>
</form>

<style>
  form {
    display: grid;
    gap: var(--space-3);
  }
</style>

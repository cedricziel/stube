<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { dayPath, type Calendar, type Opened, type Outcome } from "./api.ts";
  import Confirm from "./Confirm.svelte";

  let {
    ctx,
    opened,
    from,
    day,
    busy = $bindable(),
    done,
  }: {
    ctx: ModuleContext;
    /** The event, or the day of it, to delete. */
    opened: Opened;
    /** The calendar that the event is in. */
    from: Calendar | undefined;
    /** That day in words. */
    day: string;
    busy: boolean;
    done: (result: Outcome, denied?: ProblemError) => Promise<void>;
  } = $props();
  const one = $derived(opened.repeats && opened.recurrence !== null);
  const where = $derived(
    from?.seen_by === "you"
      ? "here and on your phone"
      : from?.seen_by === "people"
        ? "for everyone who sees this calendar and on their phones"
        : "for everyone in the household and on their phones",
  );
</script>

<Confirm
  {ctx}
  title={one
    ? `Delete “${opened.title}” on ${day}?`
    : `Delete “${opened.title}”?`}
  description={one
    ? `The other days stay. This deletes the day ${where}.`
    : `This deletes the event${opened.repeats ? " with all its days," : ""} ${where}.`}
  action={one ? "Delete this day" : "Delete event"}
  danger
  path={dayPath(opened)}
  method="DELETE"
  etag={opened.etag}
  unknown="The server did not answer, so it is not known whether it was deleted. Try again: it is deleted only once."
  bind:busy
  done={(result: Outcome, denied?: ProblemError) =>
    denied?.status === 404 ? done("done") : done(result, denied)}
/>

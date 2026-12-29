<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import type { Calendar, Outcome } from "./api.ts";
  import { clientOf, local, type Key } from "./client.ts";
  import Confirm from "./Confirm.svelte";

  let {
    ctx,
    calendar,
    done,
  }: {
    ctx: ModuleContext;
    /** One that has no owner. */
    calendar: Calendar;
    done: (result: Outcome, denied?: ProblemError) => Promise<void>;
  } = $props();
  let busy = $state(false);
  const can = $derived(
    calendar.can_change
      ? "share, rename and delete it"
      : "change its events, and share, rename and delete it",
  );
</script>

<Confirm
  title={`Take over “${calendar.name}”?`}
  description={`Its owner has left. You become its owner, so you can ${can}. Nobody else gets or loses access.`}
  action="Take over calendar"
  ask={(header: Key) =>
    clientOf(ctx).POST("/api/calendar/v1/calendars/{id}/take-over", {
      params: { path: { id: local(calendar.id) }, header },
    })}
  unknown="The server did not answer, so it is not known whether the calendar is yours. Try again: you take it over only once."
  conflict="This calendar has an owner now."
  full="You have 20 calendars, which is the most that one person can have. A deleted one counts until it is gone for good."
  bind:busy
  {done}
/>

<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { count, type Calendar, type Outcome } from "./api.ts";
  import Confirm from "./Confirm.svelte";

  let {
    ctx,
    calendar,
    done,
  }: {
    ctx: ModuleContext;
    calendar: Calendar;
    done: (result: Outcome, denied?: ProblemError) => Promise<void>;
  } = $props();
  let busy = $state(false);
  const what = $derived(
    calendar.events
      ? `This deletes the calendar with its ${count(calendar, ctx.session.locale)}.`
      : "This deletes the calendar. It has no events.",
  );
</script>

<Confirm
  {ctx}
  title={`Delete “${calendar.name}”?`}
  description={`${what} You can restore it for 30 days under More actions, Deleted calendars.`}
  action="Delete calendar"
  danger
  path={`/api/calendar/v1/calendars/${calendar.id.slice(-36)}`}
  method="DELETE"
  unknown="The server did not answer, so it is not known whether it was deleted. Try again: it is deleted only once."
  bind:busy
  done={(result: Outcome, denied?: ProblemError) =>
    denied?.status === 404 ? done("done") : done(result, denied)}
/>

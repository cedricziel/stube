<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { count, type Calendar, type Outcome } from "./api.ts";
  import { clientOf, local, type Key } from "./client.ts";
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
  /** Who else has it now. A share does not come back with the calendar. */
  const shared = $derived(calendar.seen_by !== "you");
  const what = $derived(
    calendar.events
      ? `This deletes the calendar with its ${count(calendar, ctx.session.locale)}.`
      : "This deletes the calendar. It has no events.",
  );
</script>

<Confirm
  title={`Delete “${calendar.name}”?`}
  description={what +
    (shared ? " The others no longer see it." : "") +
    " You can restore it for 30 days under More actions, Deleted calendars." +
    (shared ? " Then only you see it." : "")}
  action="Delete calendar"
  danger
  ask={(header: Key) =>
    clientOf(ctx).DELETE("/api/calendar/v1/calendars/{id}", {
      params: { path: { id: local(calendar.id) }, header },
    })}
  unknown="The server did not answer, so it is not known whether it was deleted. Try again: it is deleted only once."
  bind:busy
  done={(result: Outcome, denied?: ProblemError) =>
    denied?.status === 404 ? done("done") : done(result, denied)}
/>

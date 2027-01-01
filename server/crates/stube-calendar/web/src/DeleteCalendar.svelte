<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { count, subscribed, type Calendar, type Outcome } from "./api.ts";
  import { clientOf, local, type Key } from "./client.ts";
  import Confirm from "./Confirm.svelte";
  import { texts } from "./texts/index.ts";

  const t = texts();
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
  const feed = $derived(subscribed(calendar));
  const what = $derived(
    calendar.events ? count(calendar, ctx.session.locale) : undefined,
  );
</script>

<Confirm
  title={feed
    ? t.unsubscribe.title(calendar.name)
    : t.deleteCalendar.title(calendar.name)}
  description={feed
    ? t.unsubscribe.description(calendar.events || undefined, what, shared)
    : t.deleteCalendar.description(what, shared)}
  action={feed ? t.menu.unsubscribe : t.menu.deleteCalendar}
  danger
  ask={(header: Key) =>
    clientOf(ctx).DELETE("/api/calendar/v1/calendars/{id}", {
      params: { path: { id: local(calendar.id) }, header },
    })}
  unknown={t.unanswered.deleted}
  bind:busy
  done={(result: Outcome, denied?: ProblemError) =>
    denied?.status === 404 ? done("done") : done(result, denied)}
/>

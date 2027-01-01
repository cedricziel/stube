<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { subscribed, type Calendar, type Outcome } from "./api.ts";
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
    /** One that has no owner. */
    calendar: Calendar;
    done: (result: Outcome, denied?: ProblemError) => Promise<void>;
  } = $props();
  let busy = $state(false);
</script>

<Confirm
  title={t.takeOver.title(calendar.name)}
  description={
    subscribed(calendar)
      ? t.takeOver.subscription
      : t.takeOver.description(calendar.can_change)
  }
  action={t.menu.takeOver}
  ask={(header: Key) =>
    clientOf(ctx).POST("/api/calendar/v1/calendars/{id}/take-over", {
      params: { path: { id: local(calendar.id) }, header },
    })}
  unknown={t.unanswered.taken}
  conflict={t.takeOver.conflict}
  full={t.takeOver.full}
  bind:busy
  {done}
/>

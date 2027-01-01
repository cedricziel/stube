<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { daysOf, type Calendar, type Opened, type Outcome } from "./api.ts";
  import { clientOf, local, type Key } from "./client.ts";
  import Confirm from "./Confirm.svelte";
  import { texts } from "./texts/index.ts";

  const t = texts();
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
  const following = $derived(opened.following);
  const one = $derived(
    opened.repeats && opened.recurrence !== null && !following,
  );
  const seen = $derived(from?.seen_by ?? "household");
</script>

<Confirm
  title={following
    ? t.deleteEvent.titleFrom(opened.title, day)
    : one
      ? t.deleteEvent.titleOn(opened.title, day)
      : t.deleteEvent.title(opened.title)}
  description={following
    ? t.deleteEvent.following(seen)
    : one
      ? t.deleteEvent.one(seen)
      : t.deleteEvent.all(opened.repeats, seen)}
  action={following
    ? t.menu.deleteFollowing
    : one
      ? t.menu.deleteOne
      : t.menu.delete}
  danger
  ask={(key: Key) =>
    clientOf(ctx).DELETE("/api/calendar/v1/events/{id}", {
      params: {
        path: { id: local(opened.id) },
        query: daysOf(opened),
        header: { ...key, "If-Match": opened.etag },
      },
    })}
  unknown={t.unanswered.deleted}
  bind:busy
  done={(result: Outcome, denied?: ProblemError) =>
    denied?.status === 404 ? done("done") : done(result, denied)}
/>

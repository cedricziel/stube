<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { people, type Calendar, type Opened, type Outcome } from "./api.ts";
  import { clientOf, local, type Key } from "./client.ts";
  import Confirm from "./Confirm.svelte";
  import { texts } from "./texts/index.ts";

  const t = texts();
  let {
    ctx,
    opened,
    from,
    to,
    busy = $bindable(),
    done,
  }: {
    ctx: ModuleContext;
    opened: Opened;
    /** The calendar that the event is in. */
    from: Calendar | undefined;
    /** The calendar that the event goes to. */
    to: Calendar;
    busy: boolean;
    done: (
      result: Outcome,
      denied?: ProblemError,
      id?: string,
    ) => Promise<void>;
  } = $props();
  const name = $derived(to.name);
  /** What the people lose who have the event now. */
  const loss = $derived.by(() => {
    if (!from || from.seen_by === "you") return "";
    if (to.seen_by === "people") return t.move.lose(from.name);
    // Whoever sees a shared calendar is in the household. Everyone can change the default one.
    return to.kind === "added" ? t.move.loseChange(from.name) : "";
  });
</script>

<Confirm
  title={t.move.title(opened.title, name)}
  description={(opened.repeats ? t.move.allDays : "") +
    (to.seen_by === "household"
      ? t.move.household(to.kind !== "added") + loss
      : to.seen_by === "people"
        ? t.move.people(people(to)) + loss
        : from?.seen_by !== "you"
          ? t.move.others
          : t.move.you) +
    (opened.has_reminder && to.seen_by !== "you" ? t.move.reminder : "")}
  action={t.menu.moveTo(name)}
  ask={(key: Key) =>
    clientOf(ctx).POST("/api/calendar/v1/events/{id}/move", {
      params: {
        path: { id: local(opened.id) },
        header: { ...key, "If-Match": opened.etag },
      },
      body: { calendar: to.id },
    })}
  unknown={t.unanswered.moved}
  conflict={t.move.conflict(name)}
  bind:busy
  {done}
/>

<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import {
    people,
    type Calendar,
    type Opened,
    type Outcome,
  } from "./api.ts";
  import { clientOf, local, type Key } from "./client.ts";
  import Confirm from "./Confirm.svelte";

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
    done: (result: Outcome, denied?: ProblemError, id?: string) => Promise<void>;
  } = $props();
  const name = $derived(to.name);
  const refresh = "Copies on their phones go away at the next refresh.";
  /** What the people lose who have the event now. */
  const loss = $derived.by(() => {
    if (!from || from.seen_by === "you") return "";
    if (to.seen_by === "people")
      return ` People who see it only in ${from.name} no longer see it. ${refresh}`;
    // Whoever sees a shared calendar is in the household. Everyone can change the default one.
    return to.kind === "added"
      ? ` People who can change it in ${from.name} may only see it there.`
      : "";
  });
</script>

<Confirm
  title={`Move “${opened.title}” to ${name}?`}
  description={(opened.repeats ? "This moves all its days. " : "") +
    (to.seen_by === "household"
      ? `Everyone in your household except guests will see ${to.kind === "added" ? "" : "and can change "}this.${loss}`
      : to.seen_by === "people"
        ? `${people(to)} will see this.${loss}`
      : from?.seen_by !== "you"
        ? `The others will no longer see it. ${refresh}`
        : "Only you see it there, as now.") +
    (opened.has_reminder && to.seen_by !== "you"
      ? " Its reminder will ring for them too."
      : "")}
  action={`Move to ${name}`}
  ask={(key: Key) =>
    clientOf(ctx).POST("/api/calendar/v1/events/{id}/move", {
      params: { path: { id: local(opened.id) }, header: { ...key, "If-Match": opened.etag } },
      body: { calendar: to.id },
    })}
  unknown="The server did not answer, so it is not known whether it was moved. Try again: it is moved only once."
  conflict={`${name} already has this event, or an earlier try still runs. Look there before you try again.`}
  bind:busy
  {done}
/>

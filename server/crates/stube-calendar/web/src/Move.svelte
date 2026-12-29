<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import {
    path,
    people,
    type Calendar,
    type Opened,
    type Outcome,
  } from "./api.ts";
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
    done: (result: Outcome, denied?: ProblemError) => Promise<void>;
  } = $props();
  const name = $derived(to.name);
</script>

<Confirm
  {ctx}
  title={`Move “${opened.title}” to ${name}?`}
  description={(opened.repeats ? "This moves all its days. " : "") +
    (to.seen_by === "household"
      ? `Everyone in your household except guests will see ${to.kind === "added" ? "" : "and can change "}this.`
      : to.seen_by === "people"
        ? `${people(to)} will see this.`
      : from?.seen_by !== "you"
        ? "The others will no longer see it. Copies on their phones go away at the next refresh."
        : "Only you see it there, as now.")}
  action={`Move to ${name}`}
  path={path(opened) + "/move"}
  method="POST"
  etag={opened.etag}
  body={{ calendar: to.id }}
  unknown="The server did not answer, so it is not known whether it was moved. Try again: it is moved only once."
  conflict={`${name} already has this event, or an earlier try still runs. Look there before you try again.`}
  bind:busy
  {done}
/>

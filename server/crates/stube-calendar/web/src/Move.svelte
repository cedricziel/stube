<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import {
    names,
    path,
    type Calendar,
    type Opened,
    type Outcome,
  } from "./api.ts";
  import Confirm from "./Confirm.svelte";

  let {
    ctx,
    opened,
    to,
    busy = $bindable(),
    done,
  }: {
    ctx: ModuleContext;
    opened: Opened;
    /** The calendar that the event goes to. */
    to: Calendar;
    busy: boolean;
    done: (result: Outcome, denied?: ProblemError) => Promise<void>;
  } = $props();
  const name = $derived(names[to.kind]);
</script>

<Confirm
  {ctx}
  title={`Move “${opened.title}” to ${name}?`}
  description={(opened.repeats ? "This moves all its days. " : "") +
    (to.kind === "shared"
      ? "Everyone in your household except guests will see and can change this."
      : "The others will no longer see it. Copies on their phones go away at the next refresh.")}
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

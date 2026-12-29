<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import type { Calendar, Outcome } from "./api.ts";
  import { clientOf, type Key } from "./client.ts";
  import Confirm from "./Confirm.svelte";

  let {
    ctx,
    calendar,
    share,
    done,
  }: {
    ctx: ModuleContext;
    calendar: Calendar;
    /** The share that names this person. */
    share: string;
    done: (result: Outcome, denied?: ProblemError) => Promise<void>;
  } = $props();
  let busy = $state(false);
  const { name, whose, owner, seen_by, can_change } = $derived(calendar);
</script>

<Confirm
  title={`Leave “${name}”?`}
  description={seen_by === "household"
    ? `This ends only the share with your name. You still see “${name}”, because the whole household has it${can_change ? ", but you may no longer be able to change it" : ""}.`
    : `You no longer see “${name}” and its events. ${owner ? `Only ${whose ?? "its owner"} can share it with you again.` : "It has no owner now who could share it with you again."}`}
  action="Leave calendar"
  danger
  ask={(header: Key) =>
    clientOf(ctx).DELETE("/api/v1/shares/{id}", { params: { path: { id: share }, header } })}
  unknown="The server did not answer, so it is not known whether you left. Try again: you leave only once."
  bind:busy
  done={(result: Outcome, denied?: ProblemError) =>
    denied?.status === 404 ? done("done") : done(result, denied)}
/>

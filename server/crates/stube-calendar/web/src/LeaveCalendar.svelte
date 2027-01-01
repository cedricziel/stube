<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import type { Calendar, Outcome } from "./api.ts";
  import { clientOf, type Key } from "./client.ts";
  import Confirm from "./Confirm.svelte";
  import { texts } from "./texts/index.ts";

  const t = texts();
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
  title={t.leave.title(name)}
  description={seen_by === "household"
    ? t.leave.household(name, can_change)
    : t.leave.people(name) + (owner ? t.leave.again(whose) : t.leave.noOwner)}
  action={t.menu.leave}
  danger
  ask={(header: Key) =>
    clientOf(ctx).DELETE("/api/v1/shares/{id}", {
      params: { path: { id: share }, header },
    })}
  unknown={t.unanswered.left}
  bind:busy
  done={(result: Outcome, denied?: ProblemError) =>
    denied?.status === 404 ? done("done") : done(result, denied)}
/>

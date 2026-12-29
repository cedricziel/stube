<script lang="ts">
  import { onMount, tick } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Spinner } from "@stube/ui";
  import {
    calendars,
    colours,
    count,
    request,
    signedOut,
    type Calendar,
  } from "./api.ts";

  let {
    ctx,
    done,
  }: {
    ctx: ModuleContext;
    /** `problem` ended the access to all calendars. */
    done: (restored?: Calendar, problem?: ProblemError) => void;
  } = $props();

  let places = $state.raw<Calendar[]>();
  let busy = $state<string>();
  let failed = $state<string>();
  let list = $state<HTMLElement>();
  /** One key for every attempt to restore a calendar, so that a lost answer does no harm. */
  const keys: Record<string, string> = {};
  const locale = $derived(ctx.session.locale);
  const until = ({ restorable_until: day }: Calendar) =>
    day
      ? `, until ${new Intl.DateTimeFormat(locale, { dateStyle: "long" }).format(new Date(day))}`
      : "";

  /** What a person can do about a failure that did not end their access. */
  function refused(error: unknown, words: string) {
    if (ctx.signal.aborted) return;
    if (signedOut(error))
      failed = "You are signed out. Reload the page and sign in again.";
    else if (error instanceof ProblemError && error.status === 403)
      done(undefined, error);
    else failed = words;
  }

  async function load() {
    try {
      places = await calendars(ctx, true);
    } catch (error) {
      refused(error, "Could not load the deleted calendars.");
    }
  }

  async function restore(place: Calendar) {
    busy = place.id;
    failed = undefined;
    const key = (keys[place.id] ??= JSON.stringify(crypto.randomUUID()));
    try {
      const path = `/api/calendar/v1/calendars/${place.id.slice(-36)}/restore`;
      const headers = { "Idempotency-Key": key };
      const answer = await request(ctx, path, { method: "POST", headers });
      done((await answer.json()) as Calendar);
    } catch (error) {
      if (error instanceof ProblemError && error.status === 404) {
        await load();
        failed ??= `“${place.name}” cannot be restored any more.`;
      } else
        refused(
          error,
          "The server did not answer, so it is not known whether it was restored. Try again: it is restored only once.",
        );
    } finally {
      busy = undefined;
    }
    await tick();
    list?.focus();
  }

  onMount(() => void load());
</script>

<Dialog
  locked={busy !== undefined}
  bind:open={
    () => true,
    (open) => {
      if (!open) done();
    }
  }
  title="Deleted calendars"
  description="You can restore a calendar for 30 days, with all its events. Only you see it then."
>
  <div bind:this={list} tabindex="-1">
    {#if failed}<p role="alert">{failed}</p>{/if}
    {#if places?.length}
      <ul>
        {#each places as place (place.id)}
          <li>
            <span class="dot" style={colours(place)}></span>
            <span class="name">
              {place.name}
              <small>{count(place, locale)}{until(place)}</small>
            </span>
            <Button
              size="sm"
              aria-label={`Restore ${place.name}`}
              disabled={busy !== undefined}
              loading={busy === place.id}
              onclick={() => void restore(place)}
            >
              Restore
            </Button>
          </li>
        {/each}
      </ul>
    {:else if places}
      <p class="none">You have no deleted calendars.</p>
    {:else if !failed}
      <Spinner label="Loading deleted calendars" />
    {/if}
  </div>
  {#snippet actions()}
    {#if failed && !places}
      <Button
        onclick={() => {
          failed = undefined;
          void load();
        }}
      >
        Try again
      </Button>
    {/if}
    <Button
      disabled={busy !== undefined}
      onclick={() => {
        done();
      }}
    >
      Close
    </Button>
  {/snippet}
</Dialog>

<style>
  div {
    outline: none;
  }
  ul {
    display: grid;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .dot {
    flex: none;
    width: var(--space-3);
    height: var(--space-3);
    border-radius: var(--radius-full);
    background: var(--edge);
  }
  .name {
    flex: 1 1 auto;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  small {
    display: block;
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  p {
    margin: 0 0 var(--space-3);
    color: var(--danger);
  }
  .none {
    margin: 0;
    color: var(--ink-muted);
  }
</style>

<script lang="ts">
  import { onMount, tick } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Spinner } from "@stube/ui";
  import {
    calendars,
    colours,
    count,
    signedOut,
    type Calendar,
  } from "./api.ts";
  import { clientOf, local, newKey, retryAfter } from "./client.ts";
  import { texts } from "./texts/index.ts";

  const t = texts();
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
  const keys: Record<string, ReturnType<typeof newKey>> = {};
  const locale = $derived(ctx.session.locale);
  const until = ({ restorable_until: day }: Calendar) =>
    day
      ? t.deleted.until(
          new Intl.DateTimeFormat(locale, { dateStyle: "long" }).format(
            new Date(day),
          ),
        )
      : "";

  /** What a person can do about a failure that did not end their access. */
  function refused(error: unknown, words: string) {
    if (ctx.signal.aborted) return;
    if (signedOut(error)) failed = t.deleted.signedOut;
    else if (error instanceof ProblemError && error.status === 403)
      done(undefined, error);
    else if (error instanceof ProblemError && error.status === 429) {
      const wait = retryAfter(error);
      failed =
        wait !== undefined
          ? t.subscription.rateLimited(wait)
          : (error.detail ?? error.title);
    } else failed = words;
  }

  async function load() {
    try {
      places = await calendars(ctx, true);
    } catch (error) {
      refused(error, t.deleted.loadFailed);
    }
  }

  async function restore(place: Calendar) {
    busy = place.id;
    failed = undefined;
    const header = (keys[place.id] ??= newKey());
    try {
      const { data } = await clientOf(ctx).POST(
        "/api/calendar/v1/calendars/{id}/restore",
        {
          params: { path: { id: local(place.id) }, header },
        },
      );
      done(data);
    } catch (error) {
      if (error instanceof ProblemError && error.status === 404) {
        await load();
        failed ??= t.deleted.tooLate(place.name);
      } else refused(error, t.unanswered.restored);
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
  title={t.deleted.title}
  description={t.deleted.description}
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
              aria-label={t.deleted.restoreOne(place.name)}
              disabled={busy !== undefined}
              loading={busy === place.id}
              onclick={() => void restore(place)}
            >
              {t.deleted.restore}
            </Button>
          </li>
        {/each}
      </ul>
    {:else if places}
      <p class="none">{t.deleted.none}</p>
    {:else if !failed}
      <Spinner label={t.deleted.loading} />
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
        {t.tryAgain}
      </Button>
    {/if}
    <Button
      disabled={busy !== undefined}
      onclick={() => {
        done();
      }}
    >
      {t.close}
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

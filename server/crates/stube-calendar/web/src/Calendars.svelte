<script lang="ts">
  import { Button, Checkbox, Icon, MenuButton } from "@stube/ui";
  import { ofOther, ownerless, type Calendar } from "./api.ts";
  import { calendarActions, type CalendarSteps } from "./item-actions.ts";
  import { problemText, refreshedText, stateText } from "./subscription.ts";
  import { texts } from "./texts/index.ts";

  let {
    places,
    hidden,
    hide,
    steps,
    add,
    subscribe,
    locale,
    watching,
  }: {
    places: Calendar[];
    /** The IDs of those that this person does not want to see. */
    hidden: string[];
    hide: (place: Calendar, away: boolean) => void;
    steps: CalendarSteps;
    /** Asks for a new calendar. None for a guest, who adds none. */
    add: (() => void) | undefined;
    /** Opens the form to subscribe. None for a guest. */
    subscribe: (() => void) | undefined;
    locale: string;
    /** The calendars whose requested reads are followed. */
    watching: readonly string[];
  } = $props();

  const t = texts();
  const id = $props.id();
  const groups = $derived(
    (
      [
        ["you", t.list.you],
        ["household", t.list.household],
        ["people", t.list.people],
        ["contacts", t.list.contacts],
      ] as const
    )
      .map(([who, title]) => ({
        who,
        title,
        places: places.filter(
          ({ seen_by, birthdays }) =>
            (birthdays ? "contacts" : seen_by) === who,
        ),
      }))
      .filter(({ places }) => places.length),
  );
  const about = (place: Calendar) =>
    ofOther(place)
      ? place.whose
        ? t.list.from(place.whose)
        : t.list.withYou
      : ownerless(place)
        ? t.list.ownerLeft
        : undefined;
</script>

<div class="calendars" role="group" aria-label={t.list.label}>
  {#each groups as { who, title, places } (who)}
    <div class="group" role="group" aria-labelledby="{id}-{who}">
      <p id="{id}-{who}">{title}</p>
      {#each places as place (place.id)}
        {const note = $derived(about(place))}
        {const sub = $derived(place.subscription)}
        {const refreshed = $derived(
          sub ? refreshedText(sub, locale) : undefined,
        )}
        <div class="calendar" data-calendar={place.id}>
          <div class="head">
            <span class="name">
              <Checkbox
                label={place.name}
                {...note ? { description: note } : {}}
                swatch={place.colour}
                bind:checked={
                  () => !hidden.includes(place.id),
                  (show) => {
                    hide(place, !show);
                  }
                }
              />
            </span>
            <MenuButton
              label={t.list.more(place.name)}
              icon="more"
              variant="quiet"
              items={calendarActions(place, steps)}
            />
          </div>
          {#if sub}
            <div class="subscription">
              <p>{t.subscription.label}</p>
              {#if sub.state !== "current"}
                {const warning = $derived(
                  sub.state === "failing" || sub.state === "stopped",
                )}
                <p class={["state", { warning, info: !warning }]}>
                  <Icon name={warning ? "warning" : "info"} size="sm" />
                  <span>{stateText(sub.state)}</span>
                </p>
              {/if}
              {#if watching.includes(place.id)}
                <p class="refreshing">{t.subscription.refreshing}</p>
              {/if}
              {#if place.mine}
                {#if sub.state === "failing" || sub.problem}
                  <p>{problemText(sub.problem)}</p>
                {/if}
                {#if sub.state === "stopped"}
                  <p>{t.subscription.stoppedOwner}</p>
                {/if}
                {#if refreshed}<p>{refreshed}</p>{/if}
                {#if sub.server}
                  <p>{t.subscription.server(sub.server, sub.answered_by)}</p>
                {/if}
                {#if sub.private && sub.private > 0}
                  <p>
                    {t.subscription.privateEvents(
                      sub.private,
                      sub.private.toLocaleString(locale),
                    )}
                  </p>
                {/if}
                {#if sub.skipped && sub.skipped > 0}
                  <p>
                    {t.subscription.skippedEvents(
                      sub.skipped,
                      sub.skipped.toLocaleString(locale),
                    )}
                  </p>
                {/if}
              {:else if refreshed}
                <p>{refreshed}</p>
              {/if}
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/each}
  {#if add !== undefined || subscribe !== undefined}
    <div class="adding">
      {#if add}
        <Button size="sm" variant="quiet" onclick={add}>{t.list.add}</Button>
      {/if}
      {#if subscribe}
        <Button size="sm" variant="quiet" data-subscribe onclick={subscribe}>
          {t.list.subscribe}
        </Button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .calendars,
  .group {
    display: grid;
    gap: var(--space-4);
  }
  .adding {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .group {
    gap: var(--space-1);
  }
  p {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .calendar {
    display: grid;
    gap: var(--space-1);
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .subscription {
    display: grid;
    gap: var(--space-1);
    padding-inline-start: calc(var(--icon-md) + var(--space-2));
    color: var(--ink-muted);
    font: var(--type-meta);
    overflow-wrap: anywhere;
  }
  .subscription p {
    margin: 0;
  }
  .state {
    display: flex;
    align-items: flex-start;
    gap: var(--space-1);
    width: fit-content;
  }
  .state.warning {
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-xs);
    background: var(--warning-soft);
    color: var(--warning);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  .state.info {
    color: var(--info);
  }
  .refreshing {
    color: var(--ink);
  }
</style>

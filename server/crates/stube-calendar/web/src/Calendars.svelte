<script lang="ts">
  import { Button, Checkbox, MenuButton } from "@stube/ui";
  import { ofOther, ownerless, type Calendar } from "./api.ts";
  import { calendarActions, type CalendarSteps } from "./item-actions.ts";
  import { texts } from "./texts/index.ts";

  let {
    places,
    hidden,
    hide,
    steps,
    add,
  }: {
    places: Calendar[];
    /** The IDs of those that this person does not want to see. */
    hidden: string[];
    hide: (place: Calendar, away: boolean) => void;
    steps: CalendarSteps;
    /** Asks for a new calendar. None for a guest, who adds none. */
    add: (() => void) | undefined;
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
          ({ seen_by, birthdays }) => (birthdays ? "contacts" : seen_by) === who,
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
        {@const note = about(place)}
        <div class="calendar" data-calendar={place.id}>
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
      {/each}
    </div>
  {/each}
  {#if add}
    <span>
      <Button size="sm" variant="quiet" onclick={add}>{t.list.add}</Button>
    </span>
  {/if}
</div>

<style>
  .calendars,
  .group {
    display: grid;
    gap: var(--space-4);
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
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
</style>

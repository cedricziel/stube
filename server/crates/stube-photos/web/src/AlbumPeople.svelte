<script lang="ts">
  import { albumPageTexts } from "./texts/album-en.ts";

  /** Who an album is shared with: on its cover, or beside Select where the cover has no room. */
  let {
    people,
    everyone,
    pictured = false,
  }: {
    /** The names of the people the album is shared with, for those who may be told. */
    people: readonly string[];
    everyone: boolean;
    /** They stand on a picture, which needs an edge around them. */
    pictured?: boolean;
  } = $props();

  const texts = albumPageTexts();
  const SHOWN = 4;
</script>

{#if everyone || people.length > 0}
  <div class={["people", { pictured }]} data-album-people>
    <span class="spoken">
      {everyone ? texts.withEveryone : texts.withPeople(people)}
    </span>
    {#if everyone}
      <span class="all" aria-hidden="true">{texts.everyone}</span>
    {:else}
      <span class="initials" aria-hidden="true">
        {#each people.slice(0, SHOWN) as name, index (index)}
          <span data-initial>
            {String.fromCodePoint(name.codePointAt(0) ?? 63).toUpperCase()}
          </span>
        {/each}
        {#if people.length > SHOWN}<span data-initial>
            +{people.length - SHOWN}
          </span>{/if}
      </span>
    {/if}
  </div>
{/if}

<style>
  .initials {
    display: flex;
    gap: var(--space-1);
  }
  .initials > span,
  .all {
    display: grid;
    place-items: center;
    min-width: var(--control-md);
    min-height: var(--control-md);
    border-radius: var(--radius-full);
    background: var(--accent-soft);
    color: var(--accent-ink);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  .all {
    padding-inline: var(--space-3);
  }
  .spoken {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  /* An edge of its own, so that a chip shows on any picture in either theme. */
  .pictured :is(.initials > span, .all) {
    border: 1px solid var(--on-media);
  }
</style>

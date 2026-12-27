<script lang="ts">
  import { coverUrl } from "./albums.ts";
  import type { ApiAccess } from "@stube/sdk";

  /** The wide top of an album: its cover, its title, what is in it and who it is shared with. */
  let {
    api,
    title,
    cover,
    contents,
    people,
    everyone,
    heading = $bindable(),
  }: {
    api: ApiAccess;
    title: string;
    cover: string | null;
    /** Dates and counts; empty while they are not all known. */
    contents: string;
    /** The names of the people the album is shared with, for those who may be told. */
    people: readonly string[];
    everyone: boolean;
    heading?: HTMLElement | undefined;
  } = $props();

  const SHOWN = 4;
  const source = $derived(cover ? coverUrl(api, cover, "preview") : null);
  /** The cover that could not be shown; another one is tried again. */
  let broken: string | null = $state(null);
  const pictured = $derived(source !== null && broken !== source);
  const shared = $derived(
    everyone
      ? "Shared with everyone in the household"
      : people.length > 0
        ? `Shared with ${new Intl.ListFormat("en").format(people)}`
        : "",
  );
</script>

<!-- The container is a box of its own: on the page it would also hold what is fixed inside it. -->
<div class="frame">
<div class="cover" data-album-header data-plain={pictured ? undefined : ""}>
  {#if pictured && source}
    <img
      src={source}
      alt=""
      onerror={() => {
        broken = source;
      }}
    />
  {/if}
  <div class="caption">
    <div class="words">
      <h1 tabindex="-1" data-album-heading bind:this={heading}>{title}</h1>
      {#if contents}<p>{contents}</p>{/if}
    </div>
    {#if shared}
      <div class="people">
        <span class="spoken">{shared}</span>
        {#if everyone}
          <span class="all" aria-hidden="true">Everyone</span>
        {:else}
          <span class="initials" aria-hidden="true">
            {#each people.slice(0, SHOWN) as name, index (index)}
              <span data-initial>{String.fromCodePoint(name.codePointAt(0) ?? 63).toUpperCase()}</span>
            {/each}
            {#if people.length > SHOWN}<span data-initial>+{people.length - SHOWN}</span>{/if}
          </span>
        {/if}
      </div>
    {/if}
  </div>
</div>
</div>

<style>
  .frame {
    flex: none;
    container-type: inline-size;
  }
  .cover {
    position: relative;
    display: flex;
    flex: none;
    flex-direction: column;
    justify-content: flex-end;
    min-height: calc(var(--space-16) * 4);
    overflow: hidden;
    border-radius: var(--radius-lg);
    background: var(--media);
    color: var(--on-media);
  }
  .cover[data-plain] {
    background: var(--accent);
    color: var(--on-accent);
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .caption {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    align-items: flex-end;
    justify-content: space-between;
    padding: var(--space-10) var(--space-4) var(--space-4);
  }
  /* Dark enough behind every line for white text on a white photo. */
  .cover:not([data-plain]) .caption {
    background: linear-gradient(
      transparent,
      color-mix(in srgb, var(--media) 70%, transparent) var(--space-10),
      color-mix(in srgb, var(--media) 80%, transparent)
    );
  }
  .words {
    min-width: 0;
  }
  h1 {
    margin: 0;
    overflow-wrap: anywhere;
    outline: none;
    font: var(--type-title);
    letter-spacing: var(--type-title-tracking);
  }
  p {
    margin: 0;
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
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
  @container (max-width: 480px) {
    .cover {
      min-height: calc(var(--space-10) * 4);
    }
  }
</style>

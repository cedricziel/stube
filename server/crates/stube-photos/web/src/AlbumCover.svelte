<script lang="ts">
  import { coverUrl } from "./albums.ts";
  import { albumPageTexts } from "./texts/album-en.ts";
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

  const texts = albumPageTexts();
  const SHOWN = 4;
  let frame: HTMLElement | undefined = $state();
  /** A narrow window has no room for the people on the picture. */
  let narrow = $state(false);
  $effect(() => {
    const node = frame;
    if (!node || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      narrow = node.clientWidth > 0 && node.clientWidth <= 480;
    });
    observer.observe(node);
    return () => {
      observer.disconnect();
    };
  });
  const source = $derived(cover ? coverUrl(api, cover, "preview") : null);
  /** The cover that could not be shown; another one is tried again. */
  let broken: string | null = $state(null);
  const pictured = $derived(source !== null && broken !== source);
  const shared = $derived(
    everyone
      ? texts.withEveryone
      : people.length > 0
        ? texts.withPeople(people)
        : "",
  );
</script>

<div class={["frame", { narrow }]} bind:this={frame}>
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
        <!-- Kept while unknown, so that nothing moves when it arrives. -->
        <p data-album-contents>{contents}</p>
      </div>
      {#if !narrow}{@render audience()}{/if}
    </div>
  </div>
  {#if narrow}{@render audience()}{/if}
</div>

{#snippet audience()}
  {#if shared}
    <div class="people">
      <span class="spoken">{shared}</span>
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
{/snippet}

<style>
  .frame {
    container-type: inline-size;
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--space-2);
  }
  .cover {
    position: relative;
    display: flex;
    flex: none;
    flex-direction: column;
    justify-content: flex-end;
    min-height: calc(var(--space-16) * 4);
    overflow: hidden;
    background: var(--media);
    color: var(--on-media);
  }
  /* Without a picture there is nothing to make room for. */
  .frame .cover[data-plain] {
    min-height: 0;
    background: var(--accent-soft);
    color: var(--accent-ink);
  }
  .cover[data-plain] .caption {
    padding-block: var(--space-6);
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
    padding: var(--space-10) var(--space-6) var(--space-4);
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
    min-height: 1lh;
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
  /* An edge of its own, so that a chip shows on any picture in either theme. */
  .cover:not([data-plain]) :is(.initials > span, .all) {
    border: 1px solid var(--on-media);
  }
  .narrow > .people {
    padding-inline: var(--space-6);
  }
  .narrow .cover {
    min-height: calc(var(--space-10) * 5);
  }
  /* The line takes two here; kept from the start, the title does not move when it arrives. */
  .narrow p {
    min-height: 2lh;
  }
  /* On the narrowest phones, what is new to the reader takes a third. */
  @container (max-width: 20rem) {
    .narrow p {
      min-height: 3lh;
    }
  }
  /* An album without a picture is nearly always an empty one, which has nothing to say here. */
  .frame .cover[data-plain] p {
    min-height: 0;
  }
</style>

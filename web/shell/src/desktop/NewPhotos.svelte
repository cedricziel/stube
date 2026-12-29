<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { texts } from "../texts/index.ts";
  import { age } from "./age.ts";
  import { type NewPhotos, newPhotos } from "./new-photos.ts";
  import { readPart } from "./read-part.ts";

  const t = texts();

  let {
    api,
    household,
    locale,
    onopen,
  }: {
    api: Pick<ModuleContext["api"], "fetch" | "mediaUrl">;
    /** The household the page was loaded in. */
    household: string;
    locale: string;
    onopen: (id: string) => void;
  } = $props();

  let news = $state.raw<NewPhotos | null>(null);
  let now = $state.raw(new Date());
  /** The pictures that did not load are left out. */
  let broken = $state.raw<readonly string[]>([]);
  const pictures = $derived(
    news?.pictures.filter((src) => !broken.includes(src)) ?? [],
  );

  readPart(
    (signal) => newPhotos(api, household, signal),
    (found) => {
      now = new Date();
      broken = [];
      news = found ?? null;
    },
  );
</script>

{#if news && pictures.length}
  <section aria-labelledby="home-photos" data-photos>
    <h2 id="home-photos">
      {news.from ? t.home.photos.from(news.from) : t.home.photos.title}
    </h2>
    <!-- The words around them say what the pictures are. -->
    <div class="pictures n{pictures.length}">
      {#each pictures as src, i (src)}
        <span>
          <img
            {src}
            alt=""
            onerror={() => {
              broken = [...broken, src];
            }}
          />
          {#if i === pictures.length - 1 && news.count > pictures.length}
            <span class="more">+{news.count - pictures.length}</span>
          {/if}
        </span>
      {/each}
    </div>
    <p>
      {t.home.photos.line(news.count, news.title)} · {age(
        news.changedAt,
        now,
        locale,
      )}
    </p>
    <Button
      onclick={() => {
        if (news) onopen(news.albumId);
      }}
    >
      {t.home.photos.open}
    </Button>
  </section>
{/if}

<style>
  section {
    box-sizing: border-box;
    inline-size: min(100%, calc(var(--space-16) * 7.5));
    padding: var(--space-3);
    border: 1px solid var(--line);
    border-radius: var(--radius-lg);
    background: var(--surface-raised);
  }

  h2 {
    margin: 0 0 var(--space-2);
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }

  p {
    margin: var(--space-2) 0;
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }

  /* The first one large in the left half, the others beside it, no place left empty. */
  .pictures {
    display: grid;
    grid-template: repeat(2, 1fr) / repeat(4, 1fr);
    gap: var(--space-1);
    aspect-ratio: 2;
  }

  .pictures > span {
    position: relative;
    min-inline-size: 0;
    min-block-size: 0;
    overflow: hidden;
    border-radius: var(--radius-sm);
    background: var(--surface-sunken);
  }

  .pictures > span:first-child {
    grid-area: 1 / 1 / 3 / 3;
  }

  .n1 > span:first-child {
    grid-column: 1 / 5;
  }

  .n2 > span:nth-child(2) {
    grid-area: 1 / 3 / 3 / 5;
  }

  .n3 > span:nth-child(n + 2),
  .n4 > span:nth-child(2) {
    grid-column: 3 / 5;
  }

  img {
    position: absolute;
    inline-size: 100%;
    block-size: 100%;
    object-fit: cover;
  }

  .more {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: var(--scrim);
    color: var(--on-media);
    font: var(--type-heading);
  }
</style>

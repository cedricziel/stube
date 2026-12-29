<script lang="ts">
  import { Button } from "@stube/ui";
  import { texts } from "../texts/index.ts";
  import { age } from "./age.ts";
  import type { NewPhotos } from "./new-photos.ts";

  const t = texts();

  let {
    news,
    now,
    locale,
    onopen,
    onempty,
  }: {
    news: NewPhotos;
    now: Date;
    locale: string;
    onopen: (id: string) => void;
    /** None of the pictures loaded. */
    onempty: () => void;
  } = $props();

  /** The pictures that did not load are left out, until the next read. */
  let failed = $state.raw<readonly { read: NewPhotos; src: string }[]>([]);
  const pictures = $derived(
    news.pictures.filter(
      (src) => !failed.some((one) => one.read === news && one.src === src),
    ),
  );

  const open = (): void => {
    onopen(news.albumId);
  };
</script>

<section aria-labelledby="home-photos" data-photos>
  <h2 id="home-photos">
    {news.from ? t.home.photos.from(news.from) : t.home.photos.title}
  </h2>
  <!-- For a pointer only: the button below is the one stop for keys and screen readers, and
       the words around say what the pictures are. -->
  <button
    type="button"
    class="pictures n{pictures.length}"
    tabindex="-1"
    aria-hidden="true"
    onmousedown={(event) => {
      event.preventDefault();
    }}
    onclick={open}
  >
    {#each pictures as src, i (src)}
      <span>
        <img
          {src}
          alt=""
          onerror={() => {
            failed = [...failed, { read: news, src }];
            if (!pictures.length) onempty();
          }}
        />
        {#if i === pictures.length - 1 && news.count > pictures.length}
          <span class="more">+{news.count - pictures.length}</span>
        {/if}
      </span>
    {/each}
  </button>
  <p>
    {t.home.photos.line(news.count, news.title)} · {age(
      news.changedAt,
      now,
      locale,
    )}
  </p>
  <Button onclick={open}>
    {t.home.photos.open}
  </Button>
</section>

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
    inline-size: 100%;
    padding: 0;
    border: 0;
    background: none;
    cursor: pointer;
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
    inset: 0;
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

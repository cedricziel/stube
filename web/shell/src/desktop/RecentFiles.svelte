<script lang="ts">
  import { Icon } from "@stube/ui";
  import { texts } from "../texts/index.ts";
  import { age } from "./age.ts";
  import type { RecentFile } from "./recent-files.ts";

  const t = texts();

  let {
    files,
    now,
    locale,
    onopen,
  }: {
    files: readonly RecentFile[];
    now: Date;
    locale: string;
    onopen: (id: string) => void;
  } = $props();
</script>

<section aria-labelledby="home-recent" data-recent>
  <h2 id="home-recent">{t.home.recent}</h2>
  <ul>
    {#each files as file (file.id)}
      <li>
        <button
          type="button"
          onclick={() => {
            onopen(file.id);
          }}
        >
          <Icon name={file.icon} />
          <span class="words">
            <span class="name">{file.name}</span>
            <span class="about">
              {t.home.changed(age(file.changedAt, now, locale))}
              {#if file.folder}· {file.folder}{/if}
            </span>
          </span>
        </button>
      </li>
    {/each}
  </ul>
</section>

<style>
  section {
    inline-size: min(100%, calc(var(--space-16) * 7.5));
  }

  h2 {
    margin: 0 0 var(--space-2);
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  button {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    inline-size: 100%;
    min-block-size: var(--touch-target);
    padding: var(--space-2) 0;
    border: 0;
    border-radius: var(--radius-md);
    background: none;
    color: inherit;
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    text-align: start;
    cursor: pointer;
  }

  button:hover {
    background: var(--surface-hover);
  }

  button:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .words {
    display: flex;
    flex-direction: column;
    min-inline-size: 0;
  }

  .about {
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>

<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Icon } from "@stube/ui";
  import { onMount } from "svelte";
  import { texts } from "../texts/index.ts";
  import { age } from "./age.ts";
  import { type RecentFile, recentFiles } from "./recent-files.ts";

  const t = texts();

  let {
    api,
    household,
    locale,
    onopen,
  }: {
    api: Pick<ModuleContext["api"], "fetch">;
    /** The household the page was loaded in. */
    household: string;
    locale: string;
    onopen: (id: string) => void;
  } = $props();

  let files: readonly RecentFile[] = $state.raw([]);
  let now = $state.raw(new Date());

  // Read when Home shows and when the page comes back; a late answer is dropped.
  onMount(() => {
    let run: AbortController | undefined;
    const read = async (): Promise<void> => {
      run?.abort();
      const mine = (run = new AbortController());
      let found: RecentFile[] = [];
      try {
        found = await recentFiles(api, household, mine.signal);
      } catch (error) {
        // The part stays away; the greeting and the apps do not depend on it.
        if (!mine.signal.aborted) console.warn(error);
      }
      if (mine.signal.aborted) return;
      now = new Date();
      files = found;
    };
    const shown = (): void => {
      if (document.visibilityState === "visible") void read();
    };
    void read();
    document.addEventListener("visibilitychange", shown);
    return () => {
      run?.abort();
      document.removeEventListener("visibilitychange", shown);
    };
  });
</script>

{#if files.length}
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
{/if}

<style>
  section {
    inline-size: min(100%, calc(var(--space-16) * 8));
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

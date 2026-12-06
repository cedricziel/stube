<script lang="ts">
  import type { Activity } from "./api.ts";
  import type { Formats } from "./format.ts";

  let {
    load,
    object,
    formats,
  }: {
    /** The newest activities about an object. */
    load: (object: string, signal: AbortSignal) => Promise<readonly Activity[]>;
    object: string;
    formats: Formats;
  } = $props();

  const VERBS: Record<Activity["type"], string> = {
    Create: "created",
    Update: "changed",
    Move: "moved",
    Delete: "trashed",
    Add: "restored",
    Remove: "removed",
  };

  let items = $state<readonly Activity[]>([]);

  $effect(() => {
    const leave = new AbortController();
    items = [];
    load(object, leave.signal).then(
      (found) => {
        if (!leave.signal.aborted) items = found;
      },
      (error: unknown) => {
        // Activity is a hint; the details stand without it.
        if (!leave.signal.aborted) console.error(error);
      },
    );
    return () => {
      leave.abort();
    };
  });
</script>

{#if items.length > 0}
  <section class="activity" aria-label="Recent activity">
    <h3>Recent activity</h3>
    <ul>
      {#each items as item (item)}
        <li>
          <span>
            {item.actor.name ?? "Someone"}
            {VERBS[item.type]}
            {item.object.id === object ? "it" : (item.object.name ?? "an item")}
          </span>
          <time datetime={item.published}>{formats.date(item.published)}</time>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .activity {
    margin-block-start: var(--space-4);
  }

  h3 {
    margin: 0 0 var(--space-2);
    font: var(--type-label);
    color: var(--ink-muted);
  }

  ul {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: grid;
    font: var(--type-body);
  }

  time {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>

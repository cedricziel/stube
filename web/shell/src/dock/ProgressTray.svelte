<script lang="ts">
  import { IconButton, Popover, ProgressBar } from "@stube/ui";
  import { tick } from "svelte";
  import { focusDock } from "../keys/regions.ts";
  import type { Progress, ProgressTask } from "../context/progress.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let {
    progress,
    moduleName,
    captioned = false,
  }: {
    progress: Progress;
    /** The name the dock shows for a module id. */
    moduleName: (module: string) => string;
    /** Names the button under its icon, as on a phone's bar. */
    captioned?: boolean;
  } = $props();

  const triggerId = $props.id();
  let tasks: readonly ProgressTask[] = $state([]);

  $effect(() => {
    // Read the plain list: reading the `$state` proxy back here would rerun the effect.
    tasks = progress.tasks;
    return progress.subscribe(() => {
      tasks = progress.tasks;
      if (!tasks.length && document.activeElement?.id === triggerId) {
        // Let the toolbar choose its next tab stop before restoring focus.
        void tick().then(() => {
          if (document.activeElement === document.body) focusDock();
        });
      }
    });
  });

  /** A fraction while the total is known and not empty; undefined shows an indeterminate bar. */
  const fraction = (task: ProgressTask): number | undefined =>
    task.total !== null && task.total > 0 ? task.done / task.total : undefined;
</script>

<!-- Shown while a task runs; the notifications tray (client architecture group 35) will keep it. -->
{#if tasks.length}
  <Popover title={t.dock.tasks}>
    {#snippet trigger(props)}
      <IconButton
        {...props}
        id={triggerId}
        icon="upload"
        label={t.dock.tasksRunning(tasks.length)}
        caption={captioned ? t.dock.tasksShort : undefined}
        size="lg"
      />
    {/snippet}
    <ul class="tasks">
      {#each tasks as task (`${task.module}/${task.id}`)}
        {const value = $derived(fraction(task))}
        <li>
          <span class="module">{moduleName(task.module)}</span>
          <span class="label">{task.label}</span>
          {#if value !== undefined}
            <span class="percent">{Math.round(value * 100)}%</span>
          {/if}
          <span class="bar"><ProgressBar label={task.label} {value} /></span>
        </li>
      {/each}
    </ul>
  </Popover>
{/if}

<style>
  .tasks {
    display: grid;
    gap: var(--space-3);
    min-inline-size: min(16rem, calc(100vw - 4 * var(--space-4)));
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: var(--space-1) var(--space-3);
  }

  .module {
    grid-column: 1 / -1;
    color: var(--ink-muted);
    font: var(--type-meta);
  }

  .label {
    min-inline-size: 0;
    overflow-wrap: anywhere;
  }

  .percent {
    color: var(--ink-muted);
    font-variant-numeric: tabular-nums;
  }

  .bar {
    grid-column: 1 / -1;
  }
</style>

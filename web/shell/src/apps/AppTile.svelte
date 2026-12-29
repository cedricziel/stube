<script lang="ts">
  import { Icon, type IconName } from "@stube/ui";
  import { appColour } from "./colour.ts";

  let {
    app,
    icon,
    small = false,
    large = false,
  }: {
    /** A module id, or `system:<app>`. */
    app: string;
    icon: IconName;
    /** The title bar's size; the dock's is larger. */
    small?: boolean;
    /** Home's size. */
    large?: boolean;
  } = $props();
</script>

<span
  class="tile {appColour(app)}"
  class:small
  class:large
  data-app-tile
  aria-hidden="true"
>
  <Icon name={icon} size={small ? "sm" : "lg"} />
</span>

<style>
  .tile {
    display: inline-grid;
    flex: none;
    place-items: center;
    inline-size: var(--space-10);
    block-size: var(--space-10);
    border-radius: var(--radius-md);
    color: var(--on-media);
  }

  .small {
    inline-size: var(--space-6);
    block-size: var(--space-6);
    border-radius: var(--radius-sm);
  }

  .large {
    inline-size: calc(var(--space-12) + var(--space-2));
    block-size: calc(var(--space-12) + var(--space-2));
    border-radius: var(--radius-xl);
  }

  .files {
    background: var(--app-files);
  }

  .photos {
    background: var(--app-photos);
  }

  .music {
    background: var(--app-music);
  }

  .search {
    background: var(--app-search);
  }

  .settings {
    background: var(--app-settings);
  }

  .tasks {
    background: var(--app-tasks);
  }

  .calendar {
    background: var(--app-calendar);
  }

  .contacts {
    background: var(--app-contacts);
  }

  .notes {
    background: var(--app-notes);
  }
</style>

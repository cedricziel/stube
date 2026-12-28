<script lang="ts">
  import { Icon, type IconName } from "@stube/ui";
  import { appColour } from "./colour.ts";

  let {
    app,
    icon,
    small = false,
  }: {
    /** A module id, or `system:<app>`. */
    app: string;
    icon: IconName;
    /** The title bar's size; the dock's is larger. */
    small?: boolean;
  } = $props();
</script>

<span
  class="tile {appColour(app)}"
  class:small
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

<script lang="ts">
  /** The tab bar below the content of a narrow window; a wide one has the sidebar. */
  let {
    current,
    onselect,
  }: {
    /** The section on screen. */
    current: "timeline" | "albums";
    onselect: (section: "timeline" | "albums") => void;
  } = $props();

  const sections = [
    { id: "timeline", label: "Timeline" },
    { id: "albums", label: "Albums" },
  ] as const;
</script>

<nav class="sections" aria-label="Photos sections">
  {#each sections as section (section.id)}
    <button
      type="button"
      class="section"
      data-section={section.id}
      aria-current={current === section.id ? "page" : undefined}
      onclick={() => {
        onselect(section.id);
      }}>{section.label}</button
    >
  {/each}
</nav>

<style>
  /* A row of its own below the content, so it covers neither the grid's last row nor the scrubber. */
  .sections {
    display: flex;
    flex: none;
    border-top: 1px solid var(--line);
  }
  .section {
    flex: 1;
    height: var(--touch-target);
    padding: 0 var(--space-4);
    border: 0;
    border-top: 2px solid transparent;
    background: none;
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
    cursor: pointer;
  }
  .section:hover {
    color: var(--ink);
  }
  .section:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .section[aria-current="page"] {
    border-top-color: var(--accent);
    color: var(--ink);
  }
</style>

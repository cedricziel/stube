<script lang="ts">
  let {
    variant,
    current,
    onselect,
  }: {
    /** A bar above the content on a wide page, a tab bar below it on a phone. */
    variant: "top" | "bottom";
    /** The section on screen. */
    current: "timeline" | "albums";
    onselect: (section: "timeline" | "albums") => void;
  } = $props();

  const sections = [
    { id: "timeline", label: "Timeline" },
    { id: "albums", label: "Albums" },
  ] as const;
</script>

<nav class="sections {variant}" aria-label="Photos sections">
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
  .sections {
    display: flex;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-6) 0;
    border-bottom: 1px solid var(--line);
  }
  /* A tab bar takes its own row below the content, so it covers neither the grid's last row nor the scrubber. */
  .bottom {
    flex: none;
    gap: 0;
    padding: 0;
    border-top: 1px solid var(--line);
    border-bottom: 0;
  }
  .bottom .section {
    flex: 1;
    height: var(--touch-target);
    border-top: 2px solid transparent;
    border-bottom: 0;
  }
  .bottom .section[aria-current="page"] {
    border-top-color: var(--accent);
  }
  .section {
    height: var(--control-md);
    padding: 0 var(--space-4);
    border: 0;
    border-bottom: 2px solid transparent;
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
    border-bottom-color: var(--accent);
    color: var(--ink);
  }
</style>

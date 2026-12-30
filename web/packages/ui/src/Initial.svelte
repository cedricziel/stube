<script lang="ts">
  /**
   * A person's initial in a round tile, beside their name. It is decoration: the name itself must be
   * on screen or be the control's accessible name.
   */
  let { name }: { name: string } = $props();

  const letter = $derived(
    String.fromCodePoint(name.trim().codePointAt(0) ?? 63).toLocaleUpperCase(),
  );
</script>

<span class="initial" aria-hidden="true">{letter}</span>

<style>
  .initial {
    display: inline-grid;
    flex: none;
    place-items: center;
    inline-size: var(--space-8);
    block-size: var(--space-8);
    border-radius: var(--radius-full);
    background: var(--accent);
    color: var(--on-accent);
    font: var(--type-label);
  }
</style>

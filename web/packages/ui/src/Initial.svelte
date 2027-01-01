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
  /* Grows with the text until it fills the 44 px button it may stand in. */
  .initial {
    --growth: min(1.375, var(--text-scale, 1));
    display: inline-grid;
    flex: none;
    place-items: center;
    inline-size: calc(var(--space-8) * max(1, var(--growth)));
    block-size: calc(var(--space-8) * max(1, var(--growth)));
    border-radius: var(--radius-full);
    background: var(--accent);
    color: var(--on-accent);
    font: var(--type-label);
    font-size: calc(14px * var(--growth));
  }
</style>

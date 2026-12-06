<script lang="ts">
  let {
    label,
    value,
  }: {
    label: string;
    /** Progress from 0 to 1; leave it out while the total is unknown. */
    value?: number | undefined;
  } = $props();

  const percent = $derived(
    value === undefined || !Number.isFinite(value)
      ? undefined
      : Math.round(Math.min(Math.max(value, 0), 1) * 100),
  );
</script>

<div
  class="track"
  role="progressbar"
  aria-label={label}
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={percent}
>
  <div
    class="bar"
    class:indeterminate={percent === undefined}
    style:width={percent === undefined ? undefined : `${String(percent)}%`}
  ></div>
</div>

<style>
  .track {
    height: var(--space-1);
    overflow: hidden;
    border-radius: var(--radius-full);
    background: var(--surface-sunken);
  }
  .bar {
    height: 100%;
    border-radius: inherit;
    background: var(--accent);
    transition: width var(--duration-base) var(--easing-standard);
  }
  .indeterminate {
    width: 40%;
    animation: slide calc(var(--duration-slow) * 5) var(--easing-standard)
      infinite;
  }
  @keyframes slide {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(250%);
    }
  }
  @keyframes pulse {
    50% {
      opacity: 0.4;
    }
  }
  :global([data-motion="reduce"]) .bar {
    transition: none;
  }
  :global([data-motion="reduce"]) .indeterminate {
    width: 100%;
    animation: pulse calc(var(--duration-slow) * 6) var(--easing-standard)
      infinite;
  }
</style>

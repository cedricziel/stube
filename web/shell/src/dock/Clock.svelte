<script lang="ts">
  let now = $state(new Date());

  // Woken at each new minute, so the shown one is never behind.
  $effect(() => {
    let timer: ReturnType<typeof setTimeout>;
    const tick = (): void => {
      now = new Date();
      timer = setTimeout(tick, 60_000 - (now.getTime() % 60_000));
    };
    tick();
    return () => {
      clearTimeout(timer);
    };
  });

  const time = new Intl.DateTimeFormat(undefined, {
    hour: "2-digit",
    minute: "2-digit",
  });
  const date = new Intl.DateTimeFormat(undefined, {
    weekday: "short",
    day: "numeric",
    month: "short",
  });
</script>

<time class="clock" datetime={now.toISOString()}>
  <span class="time">{time.format(now)}</span>
  <span class="date">{date.format(now)}</span>
</time>

<style>
  .clock {
    display: grid;
    justify-items: end;
    padding-inline: var(--space-2);
    color: var(--ink);
    font: var(--type-meta);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .time {
    font: var(--type-label);
  }

  .date {
    color: var(--ink-muted);
  }
</style>

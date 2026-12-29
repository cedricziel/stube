<script lang="ts">
  import { uiTexts } from "./texts/index.ts";
  import type { StatValue } from "./types.ts";
  const t = uiTexts();

  let {
    label,
    value,
    unit,
    locale,
    maximumFractionDigits = 2,
    variant = "card",
    delta,
    hint,
    loading = false,
    href,
  }: {
    label: string;
    value: StatValue;
    unit?: string;
    locale?: string;
    maximumFractionDigits?: number;
    variant?: "card" | "inline" | "compact";
    delta?: number;
    hint?: string;
    loading?: boolean;
    href?: string;
  } = $props();
  const formatted = $derived(
    typeof value === "number"
      ? `${new Intl.NumberFormat(locale, { maximumFractionDigits }).format(value)}${unit ? ` ${unit}` : ""}`
      : `${value}${unit ? ` ${unit}` : ""}`,
  );
  const change = $derived(
    `${new Intl.NumberFormat(locale, { maximumFractionDigits }).format(Math.abs(delta ?? 0))}${unit ? ` ${unit}` : ""}`,
  );
  const deltaText = $derived(
    !delta
      ? t.stat.same
      : delta > 0
        ? t.stat.more(change)
        : t.stat.less(change),
  );
</script>

{#if href}<a class="stat {variant}" {href} aria-label="{label}: {formatted}">
    {@render content()}
  </a>{:else}<div class="stat {variant}">{@render content()}</div>{/if}
{#snippet content()}
  <span class="label">{label}</span>
  {#if loading}<span
      class="skeleton"
      aria-label={t.stat.loading(label)}
      role="status"
    ></span>{:else}<strong>{formatted}</strong>{/if}
  {#if !loading && delta !== undefined}<span class="delta">
      {deltaText}
    </span>{/if}
  {#if hint}<span class="hint">{hint}</span>{/if}
{/snippet}

<style>
  .stat {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    color: var(--ink);
    font: var(--type-body);
    text-decoration: none;
    border-radius: var(--radius-md);
  }
  .card {
    padding: var(--space-4);
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .inline {
    flex-direction: row;
    align-items: baseline;
    gap: var(--space-2);
  }
  .compact {
    gap: 0;
  }
  .label,
  .hint,
  .delta {
    font: var(--type-meta);
  }
  strong {
    font: var(--type-title);
    font-variant-numeric: tabular-nums;
  }
  .compact strong {
    font: var(--type-body-strong);
  }
  .delta {
    color: var(--ink);
  }
  a:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .skeleton {
    height: var(--type-title);
    width: 60%;
    border-radius: var(--radius-xs);
    background: var(--surface-hover);
  }
</style>

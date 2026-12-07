<script lang="ts">
  import type { StatValue } from "./types.ts";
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
  const deltaText = $derived(
    delta === undefined
      ? ""
      : delta === 0
        ? "No change"
        : `${delta > 0 ? "Increase" : "Decrease"} ${new Intl.NumberFormat(locale, { maximumFractionDigits }).format(Math.abs(delta))}${unit ? ` ${unit}` : ""}`,
  );
</script>

{#if href}<a class="stat {variant}" {href} aria-label="{label}: {formatted}">
    {@render content()}
  </a>{:else}<div class="stat {variant}">{@render content()}</div>{/if}
{#snippet content()}
  <span class="label">{label}</span>
  {#if loading}<span class="skeleton" aria-label="Loading {label}" role="status"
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
    border: 1px solid var(--border);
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

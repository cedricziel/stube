<script lang="ts">
  import { reviewState, type ReviewView } from "./model.ts";
  import { texts } from "./texts/index.ts";

  let { review }: { review: ReviewView } = $props();
  const t = texts();
  const state = $derived(reviewState(review.stockValue, review.minimumValue));
</script>

<div class="review">
  <p>{review.condition}</p>
  <p>{review.effect}</p>
  <p class="meta">{review.audience}</p>
  <p class="now">
    {state === "ready"
      ? t.review.now
      : state === "below"
        ? t.review.below
        : t.review.missing}
  </p>
</div>

<style>
  .review {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-3);
    border: 1px solid var(--line);
    border-radius: var(--radius-md);
    background: var(--surface-sunken);
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .meta,
  .now {
    color: var(--ink-muted);
  }
  .meta {
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>

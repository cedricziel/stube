import { createRawSnippet, type Snippet } from "svelte";

/** A text-only snippet for a component's `children`. */
export const text = (value: string): Snippet =>
  createRawSnippet(() => ({ render: () => `<span>${value}</span>` }));

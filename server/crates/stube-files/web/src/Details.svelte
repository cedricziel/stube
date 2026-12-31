<script lang="ts">
  import { formAboveKeyboard, Icon, IconButton } from "@stube/ui";
  import type { Snippet } from "svelte";
  import type { Activity, FileNode } from "./api.ts";
  import { type Formats, iconOf, kindOf, scanStatus } from "./format.ts";
  import RecentActivity from "./RecentActivity.svelte";
  import { filesTexts } from "./texts/files.ts";
  import { frameTexts } from "./texts/frame.ts";

  let {
    node,
    label,
    formats,
    loadActivity,
    paperwork,
    archive,
    history,
    link,
    sharing,
    onclose,
  }: {
    /** The selected item, or the folder itself. */
    node: FileNode;
    /** The node's name, or its space's for a space's root folder. */
    label: string;
    formats: Formats;
    loadActivity: (
      object: string,
      signal: AbortSignal,
    ) => Promise<readonly Activity[]>;
    paperwork?: Snippet<[FileNode]> | undefined;
    archive?: Snippet<[FileNode]> | undefined;
    history?: Snippet<[FileNode]> | undefined;
    /** The node's signed-in link section, below its facts. */
    link?: Snippet<[FileNode]> | undefined;
    /** The node's sharing section, below its facts. */
    sharing?: Snippet<[string]> | undefined;
    onclose: () => void;
  } = $props();

  const { kinds, scan: scans, columns } = filesTexts();
  const { tools, details: t } = frameTexts();
  const scan = $derived(scanStatus(node, scans));
</script>

<aside class="details" aria-label={tools.details} {@attach formAboveKeyboard}>
  <div class="close">
    <IconButton label={t.close} icon="close" onclick={onclose} />
  </div>
  <div class="head">
    <span class="glyph"><Icon name={iconOf(node)} size="lg" /></span>
    <h2>{label}</h2>
  </div>
  <dl>
    <dt>{t.kind}</dt>
    <dd>{kindOf(node, kinds)}</dd>
    {#if node.size !== null}
      <dt>{columns.size}</dt>
      <dd>{formats.size(node.size)}</dd>
    {/if}
    <dt>{columns.modified}</dt>
    <dd>{formats.date(node.modified_at)}</dd>
    {#if node.media_type}
      <dt>{t.type}</dt>
      <dd>{node.media_type}</dd>
    {/if}
    {#if scan}
      <dt>{t.scan}</dt>
      <dd>{scan}</dd>
    {/if}
    {#if !node.available}
      <dt>{t.status}</dt>
      <dd>{t.unavailable}</dd>
    {/if}
  </dl>
  {@render paperwork?.(node)}
  {@render archive?.(node)}
  {@render history?.(node)}
  {@render link?.(node)}
  {@render sharing?.(node.id)}
  <RecentActivity load={loadActivity} object={node.id} {formats} />
</aside>

<style>
  .details {
    padding: var(--space-4);
    border-inline-start: 1px solid var(--line);
    background: var(--surface-raised);
    overflow-y: auto;
  }

  .close {
    display: flex;
    justify-content: end;
  }

  .head {
    display: grid;
    justify-items: center;
    gap: var(--space-2);
    margin-block-end: var(--space-4);
    text-align: center;
  }

  h2 {
    margin: 0;
    font: var(--type-title);
    overflow-wrap: anywhere;
  }

  .glyph {
    display: grid;
    place-items: center;
    inline-size: 4rem;
    block-size: 4rem;
    border-radius: var(--radius-lg);
    background: var(--accent-soft);
    color: var(--accent-ink);
  }

  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: var(--space-2) var(--space-3);
    margin: 0 0 var(--space-3);
  }

  dt {
    color: var(--ink-muted);
    font: var(--type-label);
  }

  dd {
    margin: 0;
    font: var(--type-body);
    overflow-wrap: anywhere;
  }
</style>

<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Icon } from "@stube/ui";
  import { untrack } from "svelte";
  import { type FileNode, type Mount, listMounts, scanMount } from "./api.ts";
  import { adviceOf, refusalOf } from "./mounts.ts";
  import { isAdmin } from "./places.ts";
  import { mountsTexts } from "./texts/mounts.ts";

  let {
    ctx,
    trail,
    labelOf,
  }: {
    ctx: ModuleContext;
    /** The shown folder's ancestors and the folder itself. */
    trail: readonly FileNode[];
    labelOf: (node: FileNode) => string;
  } = $props();

  const t = mountsTexts();
  const admin = untrack(() => isAdmin(ctx.session));
  const unavailable = $derived(trail.some((node) => node.available === false));
  let mount = $state<Mount | null>(null);
  let busy = $state(false);
  /** The mount of the shown external folders, if any. */
  function read(signal: AbortSignal): void {
    const ids = new Set(
      trail.filter((node) => node.origin === "external").map((node) => node.id),
    );
    if (!admin || ids.size === 0) {
      mount = null;
      return;
    }
    listMounts(ctx.api, AbortSignal.any([ctx.signal, signal])).then(
      (all) => {
        mount = all.find((m) => ids.has(m.folder)) ?? null;
      },
      (error: unknown) => {
        if (!signal.aborted && !ctx.signal.aborted) console.error(error);
      },
    );
  }

  // Read again with every listing of the folder, which live updates refresh.
  $effect(() => {
    const leave = new AbortController();
    read(leave.signal);
    return () => {
      leave.abort();
    };
  });

  const advice = $derived(
    mount && mount.state !== "ready"
      ? adviceOf(mount, ctx.session.locale, t.advice)
      : null,
  );
  const action = $derived(advice?.action);

  function confirm(): void {
    const target = mount;
    if (!target || !action) return;
    const folder = trail.find((node) => node.id === target.folder);
    const name = folder ? labelOf(folder) : t.banner.folder;
    busy = true;
    scanMount(ctx.api, target.id, action.body, ctx.signal).then(
      () => {
        busy = false;
        read(ctx.signal);
        ctx.toast(t.scanned(name), { kind: "success" });
      },
      (error: unknown) => {
        busy = false;
        // A changed count, for one, needs the current one.
        read(ctx.signal);
        ctx.toast(refusalOf(error, name, t), { kind: "error" });
      },
    );
  }
</script>

{#if unavailable || advice}
  <div class="banner" role="status">
    <Icon name="warning" />
    <p>
      {advice?.text ?? t.banner.gone}
      {#if unavailable}{t.banner.lastKnown}{/if}
    </p>
    {#if action}
      <Button disabled={busy} onclick={confirm}>{action.label}</Button>
    {/if}
  </div>
{/if}

<style>
  .banner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-block-end: 1px solid var(--line);
    background: var(--surface-sunken);
  }

  p {
    /* On a phone the button moves below the text. */
    flex: 1 1 14rem;
    margin: 0;
  }
</style>

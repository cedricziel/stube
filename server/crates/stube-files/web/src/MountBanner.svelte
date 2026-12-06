<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Icon } from "@stube/ui";
  import { untrack } from "svelte";
  import { type FileNode, type Mount, listMounts, scanMount } from "./api.ts";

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

  /** Only household admins see mount objects (spec `external-mounts`). */
  const admin = untrack(() => ["owner", "admin"].includes(ctx.session.role));
  const unavailable = $derived(trail.some((node) => !node.available));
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

  const action = $derived.by(() => {
    if (mount?.root_changed)
      return {
        text: "The disk came back as a different disk. Files leaves it alone until you accept it.",
        label: "Use the new disk",
        body: { accept_new_root: true } as const,
      };
    if (mount?.state === "removal_held" && mount.held_removals !== null) {
      const count = mount.held_removals.toLocaleString(ctx.session.locale);
      return {
        text: `A scan found ${count} items missing from the disk. They stay listed until you confirm.`,
        label: `Remove ${count} items`,
        body: { confirm_removals: mount.held_removals },
      };
    }
    return null;
  });

  function confirm(): void {
    const target = mount;
    if (!target || !action) return;
    const folder = trail.find((node) => node.id === target.folder);
    const name = folder ? labelOf(folder) : "The mount";
    busy = true;
    scanMount(ctx.api, target.id, action.body, ctx.signal).then(
      () => {
        busy = false;
        read(ctx.signal);
        ctx.toast(`${name} is being scanned.`, { kind: "success" });
      },
      (error: unknown) => {
        busy = false;
        // A changed count, for one, needs the current one.
        read(ctx.signal);
        ctx.toast(
          error instanceof Error ? error.message : `${name} could not be scanned.`,
          { kind: "error" },
        );
      },
    );
  }
</script>

{#if unavailable || action}
  <div class="banner" role="status">
    <Icon name="warning" />
    <p>
      {#if unavailable}
        The disk of this folder is unavailable. You see its last known contents.
      {/if}
      {#if action}
        {action.text}
      {/if}
    </p>
    {#if action}
      <Button disabled={busy} onclick={confirm}>{action.label}</Button>
    {/if}
  </div>
{/if}

<style>
  .banner {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-block-end: 1px solid var(--line);
    background: var(--surface-sunken);
  }

  p {
    flex: 1;
    margin: 0;
  }
</style>

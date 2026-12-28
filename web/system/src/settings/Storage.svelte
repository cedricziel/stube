<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Icon, ProgressBar, StatGrid } from "@stube/ui";
  import { call } from "../api.ts";
  import { bytes } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import { householdStats, type StorageUsage } from "../storage.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  const size = (count: number) => bytes(ctx.session, count);

  /** What the server still admits: used and reserved bytes count alike. */
  function space({ account }: StorageUsage) {
    const { used_bytes, reserved_bytes, limit_bytes } = account;
    if (limit_bytes === null) return null;
    const taken = used_bytes + reserved_bytes;
    return {
      limit: limit_bytes,
      left: Math.max(limit_bytes - taken, 0),
      full: taken >= limit_bytes,
      nearly: taken >= limit_bytes * 0.9,
      fraction: limit_bytes > 0 ? used_bytes / limit_bytes : 1,
    };
  }

  async function load(): Promise<StorageUsage> {
    const { data } = await call<StorageUsage>(
      ctx.api,
      "GET",
      "/storage/usage",
      { signal: ctx.signal },
    );
    return data;
  }
</script>

<h2 class="type-title">Storage</h2>
<Loaded {load}>
  {#snippet children(usage: StorageUsage)}
    {@const room = space(usage)}
    <section class="part">
      <h3 class="type-heading">Your storage</h3>
      {#if room}
        {@const words = `${size(usage.account.used_bytes)} of ${size(room.limit)} used`}
        <p class="type-body">{words}</p>
        <ProgressBar label={words} value={room.fraction} />
      {:else}
        <p class="type-body">{size(usage.account.used_bytes)} used</p>
        <p class="type-meta muted">No limit set for your account.</p>
      {/if}
      {#if usage.account.reserved_bytes > 0}
        <p class="type-meta muted">
          {size(usage.account.reserved_bytes)} is reserved for uploads in progress.
        </p>
      {/if}
      {#if room?.nearly}
        <div class="notice" class:full={room.full}>
          <Icon name={room.full ? "error" : "warning"} />
          <div>
            <p class="type-body">
              {room.full
                ? "Your storage is full."
                : "Your storage is nearly full."}
            </p>
            <p class="type-meta">
              {room.full
                ? "New uploads are refused until there is room or your quota is raised."
                : `A file larger than ${size(room.left)} is refused.`}
              Files in the trash still count until they are deleted for good.
            </p>
          </div>
        </div>
      {/if}
    </section>
    {#if usage.household}
      <section class="part">
        <h3 class="type-heading">Household</h3>
        <StatGrid
          columns={3}
          stats={householdStats(ctx.session, usage.household)}
        />
      </section>
    {/if}
  {/snippet}
</Loaded>

<style>
  .part {
    display: grid;
    gap: var(--space-2);
    margin-block-end: var(--space-6);
  }

  .part > :global(*),
  .notice p {
    margin: 0;
  }

  .notice {
    display: flex;
    gap: var(--space-2);
    padding: var(--space-3);
    border-radius: var(--radius-sm);
    background: var(--warning-soft);
    color: var(--ink);
  }

  .notice.full {
    background: var(--danger-soft);
  }

  .muted {
    color: var(--ink-muted);
  }
</style>

<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Icon, ProgressBar, StatGrid } from "@stube/ui";
  import { apiClient } from "../api.ts";
  import { bytes } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import { householdStats, type StorageUsage } from "../storage.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let { ctx }: { ctx: ModuleContext } = $props();

  const size = (count: number) => bytes(ctx.session, count);

  /** What the server still admits: used and reserved bytes count alike. */
  function space({ account }: StorageUsage) {
    const { used_bytes, reserved_bytes, limit_bytes } = account;
    if (typeof limit_bytes !== "number") return null;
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
    const { data } = await apiClient(ctx.api).GET("/api/v1/storage/usage", {
      signal: ctx.signal,
    });
    return data;
  }
</script>

<h2 class="type-title">{t.settings.sections.storage}</h2>
<p class="intro type-body">{t.storage.intro}</p>
<Loaded {load}>
  {#snippet children(usage: StorageUsage)}
    {const room = $derived(space(usage))}
    <section class="card">
      <h3 class="type-heading">{t.storage.yours}</h3>
      {#if room}
        {const words = $derived(t.storage.usedOf(
          size(usage.account.used_bytes),
          size(room.limit),
        ))}
        <p class="type-body">{words}</p>
        <ProgressBar label={words} value={room.fraction} />
      {:else}
        <p class="type-body">
          {t.storage.used(size(usage.account.used_bytes))}
        </p>
        <p class="type-body muted">{t.storage.noLimit}</p>
      {/if}
      {#if usage.account.reserved_bytes > 0}
        <p class="type-body muted">
          {t.storage.reserved(size(usage.account.reserved_bytes))}
        </p>
      {/if}
      {#if room?.nearly}
        <div class="notice" class:full={room.full}>
          <Icon name={room.full ? "error" : "warning"} />
          <div>
            <p class="type-body">
              {room.full ? t.storage.full : t.storage.nearlyFull}
            </p>
            <p class="type-body muted">
              {room.full
                ? t.storage.fullEffect
                : t.storage.largerRefused(size(room.left))}
              {t.storage.trashCounts}
            </p>
          </div>
        </div>
      {/if}
    </section>
    {#if usage.household}
      <section class="card">
        <h3 class="type-heading">{t.storage.household}</h3>
        <StatGrid
          columns={3}
          stats={householdStats(ctx.session, usage.household)}
        />
      </section>
    {/if}
  {/snippet}
</Loaded>

<style>
  .card > :global(*),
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

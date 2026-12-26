<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { call } from "../api.ts";
  import { age } from "../format.ts";
  import Loaded from "../Loaded.svelte";

  interface Backup {
    readonly last_success_at: string | null;
    readonly last_outcome: "ok" | "full" | "failed";
  }

  let { ctx }: { ctx: ModuleContext } = $props();

  let backup: Backup | null = $state(null);

  /** Only an instance admin may read how the backups went; anyone else sees nothing. */
  async function isInstanceAdmin(): Promise<boolean> {
    try {
      const { data } = await call<{ readonly instance_admin: boolean }>(
        ctx.api,
        "GET",
        "/me",
        { signal: ctx.signal },
      );
      return data.instance_admin;
    } catch {
      return false;
    }
  }

  async function load(): Promise<void> {
    const { data } = await call<{ readonly backup: Backup | null }>(
      ctx.api,
      "GET",
      "/system/backup",
      { signal: ctx.signal },
    );
    backup = data.backup;
  }
</script>

{#await isInstanceAdmin() then admin}
  {#if admin}
    <section>
      <h3 class="type-heading">Backups</h3>
      <Loaded {load}>
        {#if !backup}
          <p>No backup recorded yet</p>
        {:else}
          {#if backup.last_success_at}
            <p>
              Last good backup: {age(ctx.session, backup.last_success_at)}
            </p>
          {/if}
          {#if backup.last_outcome === "full"}
            <p class="error">
              The backup destination is full. Free space there or choose another
              destination.
            </p>
          {:else if backup.last_outcome === "failed"}
            <p class="error">The last attempt failed.</p>
          {/if}
        {/if}
      </Loaded>
    </section>
  {/if}
{/await}

<style>
  section {
    display: grid;
    gap: var(--space-2);
  }

  h3,
  p {
    margin: 0;
  }

  .error {
    color: var(--danger);
  }
</style>

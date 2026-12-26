<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { call } from "../api.ts";
  import { age } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import { isInstanceAdmin } from "./instance.ts";

  interface Backup {
    readonly last_success_at: string | null;
    readonly last_outcome: "ok" | "full" | "failed";
  }

  interface Report {
    readonly backup: Backup | null;
    readonly alert: "stopped" | "full" | "failing" | null;
  }

  let { ctx }: { ctx: ModuleContext } = $props();

  let attempt = $state(0);

  function recheck() {
    attempt++;
    window.dispatchEvent(new Event("stube:backup-recheck"));
  }

  async function load() {
    const { data } = await call<Report>(ctx.api, "GET", "/system/backup", {
      signal: ctx.signal,
    });
    return data;
  }
</script>

{#await isInstanceAdmin(ctx) then admin}
  {#if admin}
    <section>
      <h3 class="type-heading">Backups</h3>
      {#key attempt}
        <Loaded {load}>
          {#snippet children({ backup, alert }: Report)}
            {#if !backup}
              <p>No backup recorded yet</p>
              <p>
                Check that scheduled backups are enabled and separate storage is
                connected.
              </p>
            {:else}
              {#if backup.last_success_at}
                <p>
                  Last good backup: {age(ctx.session, backup.last_success_at)}
                </p>
              {:else}
                <p>No successful backup recorded.</p>
              {/if}
              {#if alert === "stopped"}
                <p class="error">
                  Backups have stopped. Check the schedule and reconnect the
                  original storage.
                </p>
              {/if}
              {#if backup.last_outcome === "full"}
                <p class="error">
                  The backup destination is full. Free space there or choose
                  another destination.
                </p>
              {:else if backup.last_outcome === "failed"}
                <p class="error">The last attempt failed.</p>
                <p>
                  Check the backup service log and reconnect the original
                  storage before the next retry.
                </p>
              {/if}
            {/if}
            <div><Button onclick={recheck}>Check again</Button></div>
            <details>
              <summary>How to recover</summary>
              <p>
                A recorded success cannot confirm the copy still exists. Keep
                the old host offline. Have the operator run deep verification on
                a trusted copy on an empty replacement before restoring with the
                separately saved key. If either step fails, keep the replacement
                offline.
              </p>
              <p>
                Later changes will be lost. Reconnect external media separately.
                Review members, shares and sign-in methods. Revoke restored
                sessions and app passwords that should no longer work before
                reopening access.
              </p>
            </details>
          {/snippet}
        </Loaded>
      {/key}
    </section>
  {/if}
{/await}

<style>
  section,
  details[open] {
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

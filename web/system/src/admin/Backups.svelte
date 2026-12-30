<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { apiClient, type Schemas } from "../api.ts";
  import { age } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import { isInstanceAdmin } from "./instance.ts";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

  type Report = Schemas["BackupReport"];
  type LastUpdate = Schemas["LastUpdate"];

  let {
    ctx,
    heading = true,
  }: {
    ctx: ModuleContext;
    /** False where the page's title already says it. */
    heading?: boolean;
  } = $props();

  let attempt = $state(0);

  function recheck() {
    attempt++;
    window.dispatchEvent(new Event("stube:backup-recheck"));
  }

  async function load() {
    const { data } = await apiClient(ctx.api).GET("/api/v1/system/backup", {
      signal: ctx.signal,
    });
    return data;
  }

  /** What the last update did about a copy, in words. */
  function updateLine(update: LastUpdate): string {
    const when = age(ctx.session, update.at);
    switch (update.outcome) {
      case "copied":
        return t.backups.update.copied(when);
      case "no_destination":
        return t.backups.update.noDestination(when);
      case "no_step":
        return t.backups.update.noStep(when);
      default:
        return t.backups.update.withoutCopy(when, update.reason ?? null);
    }
  }
</script>

{#await isInstanceAdmin(ctx) then admin}
  {#if admin}
    <section class="card">
      {#if heading}<h3 class="type-heading">{t.backups.title}</h3>{/if}
      {#key attempt}
        <Loaded {load}>
          {#snippet children({ backup, alert, last_update }: Report)}
            {#if !backup}
              <p>{t.backups.none}</p>
              <p>
                {t.backups.noneAdvice}
              </p>
            {:else}
              {#if backup.last_success_at}
                <p>
                  {t.backups.lastGood(age(ctx.session, backup.last_success_at))}
                </p>
              {:else}
                <p>{t.backups.noSuccess}</p>
              {/if}
              {#if alert === "stopped"}
                <p class="error">
                  {t.backups.stopped}
                </p>
              {/if}
              {#if backup.last_outcome === "full"}
                <p class="error">
                  {t.backups.full}
                </p>
              {:else if backup.last_outcome === "failed"}
                <p class="error">{t.backups.failed}</p>
                <p>
                  {t.backups.failedAdvice}
                </p>
              {/if}
            {/if}
            {#if last_update}
              <p class={last_update.outcome === "without_copy" ? "error" : ""}>
                {updateLine(last_update)}
              </p>
            {/if}
            <div><Button onclick={recheck}>{t.backups.checkAgain}</Button></div>
            <details>
              <summary>{t.backups.recover}</summary>
              {#each t.backups.recoverSteps as step (step)}
                <p>{step}</p>
              {/each}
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

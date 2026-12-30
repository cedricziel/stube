<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { apiClient } from "../api.ts";
  import { dateTime } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import type { RecoveryEntry } from "./api.ts";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

  let { ctx }: { ctx: ModuleContext } = $props();

  let entries: RecoveryEntry[] = $state([]);
  const when = (iso: string) => dateTime(ctx.session, iso);
  const nameOf = (named: RecoveryEntry["account"]) =>
    named?.display_name ?? t.recoveries.deletedAccount;

  async function load(): Promise<void> {
    entries = (
      await apiClient(ctx.api).GET("/api/v1/household/audit/recoveries", {
        signal: ctx.signal,
      })
    ).data.items;
  }
</script>

<h3 class="type-heading">{t.recoveries.title}</h3>
<p class="type-body muted">
  {t.recoveries.intro}
</p>
<Loaded {load}>
  <ul class="list" aria-label={t.recoveries.title}>
    {#each entries as entry (entry.id)}
      <li class="row">
        <span class="type-body">
          {t.recoveries.issued(
            entry.issued_by?.display_name ?? null,
            nameOf(entry.account),
          )}
        </span>
        <span class="type-meta muted">
          {when(entry.issued_at)} · {entry.used_at
            ? t.recoveries.used(when(entry.used_at))
            : t.recoveries.unused}
        </span>
      </li>
    {/each}
  </ul>
  {#if entries.length === 0}
    <p class="type-body muted">
      {t.recoveries.none}
    </p>
  {/if}
</Loaded>

<style>
  .list {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    display: grid;
    gap: var(--space-1);
    padding-block: var(--space-3);
    border-block-end: 1px solid var(--line);
  }

  .row .type-meta {
    font: var(--type-meta);
  }

  p {
    margin: 0;
  }

  .muted {
    color: var(--ink-muted);
  }
</style>

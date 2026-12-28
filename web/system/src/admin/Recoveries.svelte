<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { listAll } from "../api.ts";
  import { dateTime } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import type { Named, RecoveryEntry } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  let entries: RecoveryEntry[] = $state([]);
  const when = (iso: string) => dateTime(ctx.session, iso);
  const nameOf = (named: Named | null) =>
    named?.display_name ?? "A deleted account";

  async function load(): Promise<void> {
    entries = await listAll<RecoveryEntry>(
      ctx.api,
      "/household/audit/recoveries",
      ctx.signal,
    );
  }
</script>

<h3 class="type-heading">Recovery links</h3>
<p class="type-meta muted">
  An instance admin can issue a recovery link that lets someone set up a new
  sign-in. Each link issued for a member is listed here.
</p>
<Loaded {load}>
  <ul class="list" aria-label="Recovery links">
    {#each entries as entry (entry.id)}
      <li class="row">
        <span class="type-body">
          {entry.issued_by
            ? `${entry.issued_by.display_name} issued a recovery link`
            : "A recovery link was made"} for {nameOf(entry.account)}
        </span>
        <span class="type-meta muted">
          {when(entry.issued_at)} · {entry.used_at
            ? `Used ${when(entry.used_at)}`
            : "Not used"}
        </span>
      </li>
    {/each}
  </ul>
  {#if entries.length === 0}
    <p class="type-meta">
      No recovery link was issued for a member of this household.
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

  p {
    margin: 0;
  }

  .muted {
    color: var(--ink-muted);
  }
</style>

<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import { untrack } from "svelte";
  import { apiClient, asProblem, bounded, explain, RetryKey } from "../api.ts";
  import type { ModulePackage } from "./api.ts";
  import { approvedLast, compare, lost } from "./module-review.ts";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

  let {
    ctx,
    version,
    versions,
    onapproved,
    onrefused,
    onclose,
  }: {
    ctx: ModuleContext;
    /** What the administrator decides about; it stays as it was shown. */
    version: ModulePackage;
    versions: readonly ModulePackage[];
    onapproved: (version: ModulePackage) => void;
    /** The list can be out of date. */
    onrefused: () => void;
    onclose: () => void;
  } = $props();

  const shown = untrack(() => version);
  const last = untrack(() => approvedLast(shown, versions));
  const review = compare(shown, last);
  const deleted = untrack(() => lost(shown, versions));
  const verb = shown.last_approved
    ? t.modules.startAgain
    : shown.state === "retired"
      ? t.modules.goBack
      : t.modules.approve;
  const name = shown.module_name ?? shown.repository;

  let open = $state(true);
  let busy = $state(false);
  let refusal: string | null = $state(null);
  const retry = new RetryKey();

  const effect = (kind: string): string =>
    kind === "read"
      ? t.modules.reads
      : kind === "write"
        ? t.modules.changes
        : t.modules.deletes;

  async function approve(): Promise<void> {
    if (busy || shown.sha256 === null || shown.sha256 === undefined) return;
    busy = true;
    refusal = null;
    const body = { sha256: shown.sha256 };
    try {
      const { data } = await apiClient(ctx.api).POST(
        "/api/v1/admin/module-packages/{id}/approval",
        {
          params: {
            path: { id: shown.id },
            header: { "Idempotency-Key": retry.for(body) },
          },
          body,
          signal: bounded(ctx.signal),
        },
      );
      retry.settle();
      onapproved(data);
    } catch (error) {
      const problem = asProblem(error);
      retry.settle(problem);
      refusal = explain(error);
      onrefused();
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  bind:open
  title={t.modules.question(name, shown.version)}
  description={t.modules.trust}
  {onclose}
  locked={busy}
>
  <div class="review">
    <dl>
      <dt>{t.modules.from}</dt>
      <dd>{shown.repository}</dd>
    </dl>
    {#if shown.used_before}
      <p>{t.modules.usedBefore(name)}</p>
    {/if}
    {#if deleted && last}
      <p>
        {last.state === "approved"
          ? t.modules.lost(deleted.version, last.version)
          : t.modules.lostAfterStop(deleted.version, last.version)}
      </p>
    {/if}
    <h3 class="type-heading">{t.modules.can}</h3>
    <ul aria-label={t.modules.can}>
      {#each review.actions as { action, change } (action.action)}
        <li>
          <span class="type-body-strong">
            {action.title}
            {#if change !== "same"}
              <span class="mark">
                {change === "new" ? t.modules.isNew : t.modules.doesMore}
              </span>
            {/if}
          </span>
          <span>{action.description}</span>
          <span class="type-meta muted">
            {effect(action.effect)}{action.asks ? ` ${t.modules.asks}` : ""}
          </span>
        </li>
      {/each}
    </ul>
    {#if review.gone.length > 0}
      <h3 class="type-heading">{t.modules.gone}</h3>
      <ul aria-label={t.modules.gone}>
        {#each review.gone as action (action.action)}
          <li>{action.title}</li>
        {/each}
      </ul>
    {/if}
    <dl>
      <dt>{t.modules.fingerprint}</dt>
      <dd class="type-code">{shown.sha256}</dd>
    </dl>
    {#if refusal}<p class="error" role="alert">{refusal}</p>{/if}
  </div>
  {#snippet actions()}
    <Button
      disabled={busy}
      onclick={() => {
        open = false;
      }}
    >
      {t.common.cancel}
    </Button>
    <Button variant="primary" loading={busy} onclick={() => void approve()}>
      {verb}
    </Button>
  {/snippet}
</Dialog>

<style>
  .review,
  ul {
    display: grid;
    gap: var(--space-3);
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: grid;
    gap: var(--space-1);
    padding-block-end: var(--space-3);
    border-block-end: 1px solid var(--line);
    overflow-wrap: anywhere;
  }

  li:last-child {
    border-block-end: none;
  }

  dl,
  dd,
  p,
  h3 {
    margin: 0;
  }

  dl {
    display: grid;
    gap: var(--space-1);
    overflow-wrap: anywhere;
  }

  dt,
  .muted {
    color: var(--ink-muted);
  }

  .mark {
    padding-inline: var(--space-2);
    border-radius: var(--radius-full);
    background: var(--accent-soft);
    color: var(--accent-ink);
    font: var(--type-meta);
  }

  .error {
    color: var(--danger);
  }
</style>

<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { onDestroy, untrack } from "svelte";
  import { asProblem, call, explain, type Reply } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import type { Export, Household } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  /** How often a running export is checked. */
  const POLL_MS = 2000;

  const isOwner = $derived(ctx.session.role === "owner");
  let name = $state("");
  let current = $state<Export | null>(null);
  let exporting = $state(false);
  let failure: string | null = $state(null);
  /** Kept until the server answers, so trying again cannot start a second export. */
  let key = crypto.randomUUID();

  let deleting = $state(false);
  let typed = $state("");
  let refusal: string | null = $state(null);
  let busy = $state(false);
  let deleted = $state(false);

  /** Aborted when the section closes, as the window may stay open with another section. */
  const closed = new AbortController();
  const signal = AbortSignal.any([untrack(() => ctx.signal), closed.signal]);
  onDestroy(() => {
    closed.abort();
  });

  const running = (e: Export | null) =>
    e?.status === "pending" || e?.status === "running";

  async function load(): Promise<void> {
    const { data } = await call<Household>(ctx.api, "GET", "/household", {
      signal,
    });
    name = data.name;
  }

  /** Resolves after `ms`, or rejects once the section closes. */
  const pause = (ms: number) =>
    new Promise<void>((resolve, reject) => {
      const timer = setTimeout(resolve, ms);
      signal.addEventListener("abort", () => {
        clearTimeout(timer);
        reject(signal.reason as Error);
      });
    });

  async function startExport(): Promise<void> {
    exporting = true;
    failure = null;
    try {
      const reply = await call<Export>(ctx.api, "POST", "/exports", {
        body: { scope: "household" },
        idempotencyKey: key,
        signal,
      });
      key = crypto.randomUUID();
      let latest: Export = reply.data;
      current = latest;
      while (running(latest)) {
        await pause(POLL_MS);
        const next: Reply<Export> = await call<Export>(
          ctx.api,
          "GET",
          `/exports/${encodeURIComponent(latest.id)}`,
          { signal },
        );
        latest = next.data;
        current = latest;
      }
    } catch (error) {
      if (signal.aborted) return;
      const problem = asProblem(error);
      failure = explain(problem);
      // The server stores a refusal under its key; only an unanswered request, a server
      // failure or one still running (409) keeps the key for the next try.
      if (problem.status > 0 && problem.status < 500 && problem.status !== 409)
        key = crypto.randomUUID();
      if (running(current)) current = null;
    } finally {
      exporting = false;
    }
  }

  async function deleteHousehold(): Promise<void> {
    if (busy || typed !== name) return;
    busy = true;
    refusal = null;
    try {
      await call(ctx.api, "DELETE", "/household", { signal });
      deleting = false;
      deleted = true;
    } catch (error) {
      if (deleting) refusal = explain(error);
      else failure = explain(error);
    } finally {
      busy = false;
    }
  }
</script>

<h2 class="type-title">Household data</h2>
{#if !isOwner}
  <p class="type-body">Only the household's owners can export or delete it.</p>
{:else if deleted}
  <div class="part">
    <p class="type-body" role="status">The household {name} was deleted.</p>
    <p class="type-body">
      Members lose access now. <a href="/">Go to sign-in</a>
    </p>
  </div>
{:else}
  <Loaded {load}>
    {#if failure}
      <p class="error" role="alert">{failure}</p>
    {/if}
    <section class="part">
      <h3 class="type-heading">Export</h3>
      <p class="type-meta muted">
        A ZIP archive of everything the household stored, readable without
        Stube. The download stays available for 7 days.
      </p>
      <div class="row">
        <Button
          disabled={exporting}
          loading={exporting && !running(current)}
          onclick={() => void startExport()}
        >
          Export household
        </Button>
        <p class="type-meta" role="status">
          {#if running(current)}
            Preparing the export…
          {:else if current?.status === "complete" && current.download_url}
            <a href={current.download_url}>Download the export</a>
          {:else if current?.status === "failed"}
            The export failed. Try again later.
          {/if}
        </p>
      </div>
    </section>
    <section class="part">
      <h3 class="type-heading">Delete household</h3>
      <p class="type-meta muted">
        Deletes the household and everything in it for every member. Export it
        first if you want to keep anything.
      </p>
      <div>
        <Button
          variant="danger"
          onclick={() => {
            deleting = true;
            typed = "";
            refusal = null;
          }}
        >
          Delete household
        </Button>
      </div>
    </section>
  </Loaded>
{/if}

<Dialog
  bind:open={deleting}
  title="Delete {name}?"
  description="Every member loses access at once, and all of the household's data is deleted for good."
>
  <TextField label="Type {name} to confirm" bind:value={typed} />
  {#if refusal}
    <p class="error" role="alert">{refusal}</p>
  {/if}
  {#snippet actions()}
    <Button
      onclick={() => {
        deleting = false;
      }}
    >
      Cancel
    </Button>
    <Button
      variant="danger"
      loading={busy}
      disabled={typed !== name}
      onclick={() => void deleteHousehold()}
    >
      Delete household
    </Button>
  {/snippet}
</Dialog>

<style>
  .part {
    display: grid;
    gap: var(--space-2);
    margin-block-end: var(--space-8);
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-4);
    align-items: center;
  }

  p {
    margin: 0;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }
</style>

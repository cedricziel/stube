<script lang="ts">
  import { Button, Dialog, ProgressBar, TextField } from "@stube/ui";
  import { forget } from "./trial-progress.ts";
  import { onDestroy } from "svelte";
  import type { Formats } from "./format.ts";
  import type { ModuleContext } from "@stube/sdk";
  import { copyProblem, copyPrivate, type Trial } from "./private-copy.ts";
  import { inspect, picker, supported, type Preview } from "./nextcloud.ts";

  let {
    ctx,
    home,
    formats,
    onclose,
  }: {
    ctx: ModuleContext;
    home: string | undefined;
    formats: Formats;
    onclose: () => void;
  } = $props();
  let resume = $state(false);
  let reason = $state("");
  let name = $state("");
  let trial = $state.raw<Trial | null>(null);
  let count = $state(0);
  let copying = $state<AbortController | null>(null);
  let complete = $state(false);
  let open = $state(true);
  let busy = $state(false);
  let result = $state.raw<Preview | null>(null);
  let failed = $state(false);
  const controller = new AbortController();
  onDestroy(() => {
    controller.abort();
  });

  async function choose() {
    if (busy || ctx.signal.aborted || !picker.showDirectoryPicker) return;
    const run = AbortSignal.any([ctx.signal, controller.signal]);
    busy = true;
    failed = false;
    result = null;
    try {
      const root = await picker.showDirectoryPicker({ mode: "read" });
      const preview = await inspect(root, run);
      if (!run.aborted) {
        result = preview;
        name = preview.name + " trial";
      }
    } catch (error) {
      if (
        !run.aborted &&
        !(error instanceof DOMException && error.name === "AbortError")
      )
        failed = true;
    } finally {
      busy = false;
    }
  }

  async function copy() {
    if (
      !home ||
      !result ||
      copying ||
      !supported(name) ||
      !ctx.session.accountId
    )
      return;
    const run = new AbortController();
    copying = run;
    count = 0;
    reason = "";
    resume = false;
    trial ??= {
      name,
      home,
      account: ctx.session.accountId,
      household: ctx.session.householdId,
      rows: result.entries
        .map((entry) => ({ ...entry }))
        .sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0)),
    };
    const signal = AbortSignal.any([run.signal, ctx.signal, controller.signal]);
    try {
      const finished = await copyPrivate(
        ctx.api,
        trial,
        result,
        signal,
        (index) => {
          count = index;
        },
      );
      resume = !finished;
      complete = finished && !signal.aborted;
    } catch (error) {
      reason = copyProblem(error);
      complete = false;
    } finally {
      copying = null;
    }
  }

  async function discard() {
    if (!trial?.progress) return;
    try {
      await forget(trial.progress);
      open = false;
    } catch (error) {
      reason = copyProblem(error);
    }
  }

  function showCopy() {
    const id = trial?.rows[0]?.id;
    if (id) ctx.navigate("/folder/" + id);
    open = false;
  }
</script>

<Dialog
  bind:open
  title={trial ? "Nextcloud copy" : "Preview Nextcloud folder"}
  {onclose}
>
  <div class="summary">
    {#if busy}
      <ProgressBar label="Reading local folder" />
      <p role="status">Reading local folder…</p>
    {:else if trial}
      <strong>Home / <bdi>{trial.name}</bdi></strong>
      {#if resume}
        {#if reason}<p role="alert">{reason}</p>{/if}
        <p role="status">
          This browser has a saved copy in progress. Resume only if this is the
          same source. Forgetting progress leaves both libraries unchanged.
        </p>
      {:else}
        <p role="status">
          {count} of {trial.rows.length} verified · {result?.gaps.length ?? 0} excluded
        </p>
        {#if copying}
          <ProgressBar label="Copying and verifying" />
          <p>Copying and verifying…</p>
        {:else if !complete}
          <p role="alert">
            Copy stopped. {reason}
          </p>
          <p>
            Closing keeps earlier copies. Reselect this folder and destination
            to resume.
          </p>
        {/if}
        <ul>
          {#each trial.rows as row, index (row.path)}
            <li>
              <bdi>{row.path || trial.name}</bdi> — {index < count
                ? "Verified"
                : index === count
                  ? copying
                    ? "Checking"
                    : "Unverified"
                  : "Remaining"}
            </li>
          {/each}
          {#each result?.gaps ?? [] as gap, index (index)}<li>
              <bdi>{gap}</bdi>
            </li>{/each}
        </ul>
      {/if}
      {#if !complete && !copying && trial.progress}
        <Button variant="quiet" onclick={() => void discard()}>
          Forget progress
        </Button>
      {/if}
    {:else if result}
      <div role="status">
        <strong><bdi>{result.name}</bdi></strong>
        <p>
          {result.files}
          {result.files === 1 ? "file" : "files"} · {result.folders}
          {result.folders === 1 ? "folder" : "folders"} · {formats.size(
            result.bytes,
          )}
        </p>
        <p>
          Includes the selected folder. Available space in Stube is unknown.
        </p>
        {#if result.gaps.length}<strong>
            Excluded ({result.gaps.length})
          </strong>{/if}
      </div>
      {#if result.gaps.length}
        <ul>
          {#each result.gaps as gap, index (index)}
            <li><bdi>{gap}</bdi></li>
          {/each}
        </ul>
      {/if}
      {#if result.entries.length > 1}<details>
          <summary>Included items</summary>
          <ul>
            {#each result.entries.slice(1) as entry (entry.path)}
              <li><bdi>{entry.path || result.name}</bdi></li>
            {/each}
          </ul>
        </details>{/if}
      <p>
        Copy to private Home for {ctx.session.displayName}. Existing files stay
        untouched. This browser saves progress until completion. Use a private
        browser profile.
      </p>
      <details>
        <summary>Account and household</summary>
        <p>Account {ctx.session.accountId}</p>
        <p>Household {ctx.session.householdId}</p>
      </details>
      <TextField
        label="New folder in Home"
        bind:value={name}
        error={supported(name) ? undefined : "Enter a valid folder name."}
      />
    {:else}
      <p>
        Choose one folder synced by Nextcloud on this device. Make it available
        offline first.
      </p>
      {#if failed}<p role="alert">
          Couldn’t read this folder. Check folder access and try again.
        </p>{/if}
    {/if}
    {#if !trial}<p>
        Only local items count. Shares, earlier versions and unsynced items are
        excluded. Nothing is uploaded until you confirm.
      </p>{/if}
  </div>
  {#snippet actions()}
    <Button
      variant="quiet"
      onclick={() => {
        if (copying) {
          copying.abort();
          return;
        }
        controller.abort();
        open = false;
      }}
    >
      {busy || copying ? "Stop" : "Close"}
    </Button>
    {#if complete}
      <Button variant="primary" onclick={showCopy}>Open in Files</Button>
    {:else if trial && !copying}
      <Button variant="primary" onclick={() => void copy()}>
        {resume ? "Resume copy" : "Retry copy"}
      </Button>
    {:else if !busy && !trial}
      {#if !result}
        <Button variant="primary" onclick={() => void choose()}>
          Choose folder
        </Button>
      {:else}
        <Button
          variant="primary"
          disabled={!home || !supported(name)}
          onclick={() => void copy()}
        >
          Copy to private Home
        </Button>
      {/if}
    {/if}
  {/snippet}
</Dialog>

<style>
  .summary {
    overflow-wrap: anywhere;
  }
  p,
  details,
  ul {
    margin: var(--space-2) 0;
  }
  ul {
    padding-inline-start: var(--space-5);
  }
  [role="alert"] {
    color: var(--danger);
  }
</style>

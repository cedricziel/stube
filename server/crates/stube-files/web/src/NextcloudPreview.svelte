<script lang="ts">
  import { Button, Dialog, ProgressBar, TextField } from "@stube/ui";
  import { forget } from "./trial-progress.ts";
  import { onDestroy } from "svelte";
  import type { Formats } from "./format.ts";
  import type { ModuleContext } from "@stube/sdk";
  import { copyProblem, copyPrivate, type Trial } from "./private-copy.ts";
  import { inspect, picker, supported, type Directory, type Preview } from "./nextcloud.ts";
  import type { ArchiveRefusal } from "./nextcloud-archive.ts";

  const ARCHIVE_FAILURE: Record<ArchiveRefusal, string> = {
    "too-large":
      "This ZIP is too large. The ZIP and its unpacked contents must each be 64 MiB or smaller. Choose a smaller folder and download it as a ZIP.",
    "too-many-items":
      "This ZIP has more than 1,000 items including folders. Choose a smaller folder and download it as a ZIP.",
    encrypted:
      "This ZIP contains encrypted entries. Make an unencrypted ZIP of one folder and try again.",
    "unsafe-path":
      "This ZIP contains an unsafe entry or path, such as a link, a backslash or “..”. Make a new ZIP of one folder and try again.",
    "ambiguous-path":
      "This ZIP has duplicate names or both a file and a folder with the same name. Make a new ZIP of one folder and try again.",
    "one-folder":
      "This ZIP must contain one top-level folder. Download that folder as a ZIP and try again.",
    unreadable:
      "Couldn’t read this ZIP. Check that it is complete and try a new ZIP of one folder.",
  };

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
  let failure = $state("");
  const controller = new AbortController();
  onDestroy(() => {
    controller.abort();
  });

  const useZip = $derived(!!ctx.objects.save || !picker.showDirectoryPicker);
  let input: HTMLInputElement | undefined = $state();
  let fromZip = $state(false);
  async function choose(archive?: File) {
    if (busy || ctx.signal.aborted) return;
    const run = AbortSignal.any([ctx.signal, controller.signal]);
    busy = true;
    failure = "";
    result = null;
    fromZip = !!archive;
    let archiveModule: typeof import("./nextcloud-archive.ts") | undefined;
    try {
      let root: Directory | undefined;
      if (archive) {
        archiveModule = await import("./nextcloud-archive.ts");
        root = await archiveModule.archiveFolder(archive, run);
      } else {
        root = await picker.showDirectoryPicker?.({ mode: "read" });
      }
      if (!root) return;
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
        failure = archive
          ? ARCHIVE_FAILURE[archiveModule?.archiveRefusal(error) ?? "unreadable"]
          : "Couldn’t read this folder. Check folder access and try again.";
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
    <input
      bind:this={input}
      hidden
      type="file"
      accept="application/zip"
      onchange={(event) => {
        const file = event.currentTarget.files?.[0];
        event.currentTarget.value = "";
        if (file) void choose(file);
      }}
    />
    {#if busy}
      <ProgressBar label="Reading local folder" />
      <p role="status">Reading local folder…</p>
    {:else if trial}
      <strong>Home / <bdi>{trial.name}</bdi></strong>
      {#if resume}
        {#if reason}<p role="alert">{reason}</p>{/if}
        <p role="status">
          This device has a saved copy in progress. Resume only if this is the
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
            Closing keeps earlier copies. Reselect the same {fromZip
              ? "ZIP"
              : "folder"} and destination to resume.
          </p>
        {/if}
        <!-- Folded, or a large folder's rows push Stop and Retry out of view. -->
        <details>
          <summary>Progress by item</summary>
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
          </ul>
        </details>
        {#if result?.gaps.length}
          <details>
            <summary>Excluded ({result.gaps.length})</summary>
            <ul>
              {#each result.gaps as gap, index (index)}
                <li><bdi>{gap}</bdi></li>
              {/each}
            </ul>
          </details>
        {/if}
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
        {#if !fromZip}<p>
            The browser leaves some names out without listing them, such as
            desktop.ini or names with : or ?. Compare the counts with Nextcloud.
          </p>{/if}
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
        untouched. This device saves progress until completion. {ctx.objects
          .save
          ? "Use a private device."
          : "Use a private browser profile."}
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
      {#if useZip}
        <p>
          Choose a Nextcloud ZIP with one folder. Only this snapshot is checked.
          The ZIP and its contents must each fit in 64 MiB with at most 1,000
          entries.
        </p>
      {:else}
        <p>
          Choose one folder synced by Nextcloud on this device. Make it
          available offline first. A ZIP downloaded from Nextcloud, up to 64 MiB,
          keeps names that a browser can’t read from a folder.
        </p>
      {/if}
      {#if failure}<p role="alert">{failure}</p>{/if}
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
      {#if !useZip}
        <Button variant="secondary" onclick={() => input?.click()}>
          Choose ZIP
        </Button>
      {/if}
      {#if !result}
        <Button
          variant="primary"
          onclick={() => {
            if (useZip) input?.click();
            else void choose();
          }}
        >
          {useZip ? "Choose ZIP" : "Choose folder"}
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

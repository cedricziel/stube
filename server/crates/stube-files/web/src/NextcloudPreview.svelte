<script lang="ts">
  import { Button, Dialog, ProgressBar, TextField } from "@stube/ui";
  import { forget } from "./trial-progress.ts";
  import { onDestroy } from "svelte";
  import type { Formats } from "./format.ts";
  import type { ModuleContext } from "@stube/sdk";
  import { copyProblem, copyPrivate, type Trial } from "./private-copy.ts";
  import {
    inspect,
    picker,
    supported,
    type Directory,
    type Preview,
  } from "./nextcloud.ts";
  import { importTexts } from "./texts/import.ts";
  import { noteTexts } from "./texts/note.ts";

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
  const t = importTexts();
  const { upload } = noteTexts();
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
        name = t.found.trial(preview.name);
      }
    } catch (error) {
      if (
        !run.aborted &&
        !(error instanceof DOMException && error.name === "AbortError")
      )
        failure = archive
          ? t.archive[archiveModule?.archiveRefusal(error) ?? "unreadable"]
          : t.unreadable;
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
      reason = copyProblem(error, t.problems, upload.noSpace);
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
      reason = copyProblem(error, t.problems, upload.noSpace);
    }
  }

  function showCopy() {
    const id = trial?.rows[0]?.id;
    if (id) ctx.navigate("/folder/" + id);
    open = false;
  }
</script>

<Dialog bind:open title={trial ? t.copyTitle : t.title} {onclose}>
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
      <ProgressBar label={t.start.reading} />
      <p role="status">{t.start.readingNow}</p>
    {:else if trial}
      <strong>{t.copy.home} / <bdi>{trial.name}</bdi></strong>
      {#if resume}
        {#if reason}<p role="alert">{reason}</p>{/if}
        <p role="status">
          {t.copy.kept}
        </p>
      {:else}
        <p role="status">
          {t.copy.progress(count, trial.rows.length, result?.gaps.length ?? 0)}
        </p>
        {#if copying}
          <ProgressBar label={t.copy.now} />
          <p>{t.copy.nowLong}</p>
        {:else if !complete}
          <p role="alert">
            {t.copy.stopped(reason)}
          </p>
          <p>
            {fromZip ? t.copy.againZip : t.copy.againFolder}
          </p>
        {/if}
        <!-- Folded, or a large folder's rows push Stop and Retry out of view. -->
        <details>
          <summary>{t.copy.items}</summary>
          <ul>
            {#each trial.rows as row, index (row.path)}
              <li>
                <bdi>
                  {t.copy.item(
                    row.path || trial.name,
                    index < count
                      ? t.copy.verified
                      : index > count
                        ? t.copy.remaining
                        : copying
                          ? t.copy.checking
                          : t.copy.unverified,
                  )}
                </bdi>
              </li>
            {/each}
          </ul>
        </details>
        {#if result?.gaps.length}
          <details>
            <summary>{t.excluded(result.gaps.length)}</summary>
            <ul>
              {#each result.gaps as gap, index (index)}
                <li><bdi>{t.gap(gap.path, t.gaps[gap.why])}</bdi></li>
              {/each}
            </ul>
          </details>
        {/if}
      {/if}
      {#if !complete && !copying && trial.progress}
        <Button variant="quiet" onclick={() => void discard()}>
          {t.copy.forget}
        </Button>
      {/if}
    {:else if result}
      <div role="status">
        <strong><bdi>{result.name}</bdi></strong>
        <p>
          {t.found.counts(
            result.files,
            result.folders,
            formats.size(result.bytes),
          )}
        </p>
        <p>
          {t.found.about}
        </p>
        {#if !fromZip}<p>
            {t.found.hidden}
          </p>{/if}
        {#if result.gaps.length}<strong>
            {t.excluded(result.gaps.length)}
          </strong>{/if}
      </div>
      {#if result.gaps.length}
        <ul>
          {#each result.gaps as gap, index (index)}
            <li><bdi>{t.gap(gap.path, t.gaps[gap.why])}</bdi></li>
          {/each}
        </ul>
      {/if}
      {#if result.entries.length > 1}<details>
          <summary>{t.found.included}</summary>
          <ul>
            {#each result.entries.slice(1) as entry (entry.path)}
              <li><bdi>{entry.path || result.name}</bdi></li>
            {/each}
          </ul>
        </details>{/if}
      <p>
        {t.found.copyFor(ctx.session.displayName)}
        {ctx.objects.save ? t.found.inApp : t.found.inBrowser}
      </p>
      <details>
        <summary>{t.found.who}</summary>
        <p>{t.found.account(ctx.session.accountId ?? "")}</p>
        <p>{t.found.household(ctx.session.householdId)}</p>
      </details>
      <TextField
        label={t.found.name}
        bind:value={name}
        error={supported(name) ? undefined : t.found.badName}
      />
    {:else}
      {#if useZip}
        <p>
          {t.start.zip}
        </p>
      {:else}
        <p>
          {t.start.folder}
        </p>
      {/if}
      {#if failure}<p role="alert">{failure}</p>{/if}
    {/if}
    {#if !trial}<p>
        {t.start.local}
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
      {busy || copying ? t.stop : t.close}
    </Button>
    {#if complete}
      <Button variant="primary" onclick={showCopy}>{t.copy.open}</Button>
    {:else if trial && !copying}
      <Button variant="primary" onclick={() => void copy()}>
        {resume ? t.copy.resume : t.copy.retry}
      </Button>
    {:else if !busy && !trial}
      {#if !useZip}
        <Button variant="secondary" onclick={() => input?.click()}>
          {t.start.chooseZip}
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
          {useZip ? t.start.chooseZip : t.start.chooseFolder}
        </Button>
      {:else}
        <Button
          variant="primary"
          disabled={!home || !supported(name)}
          onclick={() => void copy()}
        >
          {t.found.copy}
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

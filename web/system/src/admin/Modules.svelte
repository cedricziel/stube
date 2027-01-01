<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, Dialog, focusedElement, TextField } from "@stube/ui";
  import { onDestroy, tick } from "svelte";
  import {
    apiClient,
    asProblem,
    bounded,
    explain,
    formMessage,
    RetryKey,
    sectionSignal,
  } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import type { ModulePackage } from "./api.ts";
  import ModuleReview from "./ModuleReview.svelte";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();
  /** How often a version that the server works on is looked at. */
  const POLL_MS = 3000;
  /** The longest wait after answers that did not come. */
  const MAX_POLL_MS = 60_000;

  let { ctx }: { ctx: ModuleContext } = $props();

  // Reading the list needs an admin sign-in, so it waits until it is asked for.
  let managing = $state(false);
  let versions: readonly ModulePackage[] = $state.raw([]);
  let reviewing = $state.raw<ModulePackage | null>(null);
  let stopping = $state.raw<ModulePackage | null>(null);
  let adding = $state(false);
  let repository = $state("");
  let version = $state("");
  let problem = $state.raw<ProblemError | null>(null);
  /** What went wrong with a change, below the list. */
  let failure: string | null = $state(null);
  /** Why the list could not be read, until it was. */
  let unread: string | null = $state(null);
  /** The server refused a read that nobody asked for, so there are no more of them. */
  let refused = false;
  /** The same, in the question before stopping. */
  let refusal: string | null = $state(null);
  let busy = $state(false);
  /** The version whose review opens once the list was read again. */
  let opening: string | null = $state(null);
  let heading: HTMLElement | undefined = $state();
  const rows: Record<string, HTMLElement | null> = $state({});
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** Counts reads and changes, so that a late answer never undoes a newer one. */
  let turn = 0;
  let looking = false;
  let failures = 0;

  // svelte-ignore state_referenced_locally
  const signal = sectionSignal(ctx.signal);
  const client = $derived(apiClient(ctx.api));
  const request = new RetryKey();

  const unfinished = (v: ModulePackage) =>
    v.state === "fetching" || v.state === "checking";
  const neverApproved = (v: ModulePackage) =>
    v.state !== "approved" && v.state !== "retired";
  const nameOf = (v: ModulePackage) =>
    `${v.module_name ?? v.repository} ${v.version}`;

  /** Something changes with the next start of the server. */
  const restart = $derived(
    versions.some(
      (v) =>
        v.not_running === "restart-needed" ||
        (v.running && v.state === "retired"),
    ),
  );

  function stateOf(v: ModulePackage): string {
    const { states, notRunning, failures } = t.modules;
    switch (v.state) {
      case "fetching":
        return states.fetching;
      case "checking":
        return states.checking;
      case "ready":
        return states.ready;
      case "failed":
        return failures[v.failure ?? ""] ?? states.failed;
      case "approved":
        return v.running
          ? states.running
          : (notRunning[v.not_running ?? ""] ?? states.notRunning);
      default:
        return v.running ? states.stops : states.kept;
    }
  }

  /** False if a newer read or a change overtook the answer. */
  async function refresh(until = signal): Promise<boolean> {
    const mine = ++turn;
    const { data } = await client.GET("/api/v1/admin/module-packages", {
      signal: until,
    });
    if (mine !== turn) return false;
    unread = null;
    refused = false;
    const before = new Map(versions.map((v) => [v.id, v]));
    versions = data.items;
    for (const v of versions) {
      const old = before.get(v.id);
      if (!old || !unfinished(old)) continue;
      if (v.state === "ready") ctx.toast(t.modules.nowReady(nameOf(v)));
      if (v.state === "failed")
        ctx.toast(t.modules.nowFailed(nameOf(v)), { kind: "error" });
    }
    return true;
  }

  /** Looks again in a while, if the server works on a version or did not answer. */
  function watch(): void {
    clearTimeout(timer);
    if (signal.aborted || !(failures || versions.some(unfinished))) return;
    timer = setTimeout(
      () => void look(),
      Math.min(POLL_MS * 2 ** failures, MAX_POLL_MS),
    );
  }

  async function look(): Promise<void> {
    if (looking) return;
    if (opening || document.visibilityState === "hidden") {
      watch();
      return;
    }
    looking = true;
    try {
      await refresh(bounded(signal));
      failures = 0;
    } catch (error) {
      const { status } = asProblem(error);
      // Such as a sign-in that ended: asking again would open its question again and again.
      if (status >= 400 && status < 500 && status !== 429) {
        if (!signal.aborted) unread = explain(error);
        refused = true;
        return;
      }
      failures += 1;
    } finally {
      looking = false;
    }
    watch();
  }

  /** Somebody comes back to the page, perhaps after the restart it asked for. */
  function back(): void {
    if (!refused && (restart || versions.some(unfinished))) void look();
  }

  async function load(): Promise<void> {
    await refresh();
    watch();
  }

  /** After a change that the server did or did not accept. */
  async function readAgain(): Promise<void> {
    try {
      await refresh(bounded(signal));
      failures = 0;
    } catch {
      failures += 1;
    }
    watch();
  }

  /** The button that had the focus can be gone: then the row of `id` takes it, or the title. */
  async function keepFocus(id?: string): Promise<void> {
    await tick();
    const at = focusedElement();
    if (at && at !== document.body) return;
    (rows[id ?? ""] ?? heading)?.focus();
  }

  /** Compares with what is approved now, which another administrator can have changed. */
  async function review(v: ModulePackage): Promise<void> {
    if (opening || busy) return;
    opening = v.id;
    failure = null;
    try {
      while (!(await refresh(bounded(signal))));
      const now = versions.find((each) => each.id === v.id);
      if (now?.state === "ready" || now?.state === "retired") reviewing = now;
      else await keepFocus(v.id);
    } catch (error) {
      unread = explain(error);
    } finally {
      opening = null;
      watch();
    }
  }

  async function approved(v: ModulePackage): Promise<void> {
    reviewing = null;
    failure = null;
    ctx.toast(
      v.running
        ? t.modules.keepsRunning(nameOf(v))
        : t.modules.approved(nameOf(v)),
    );
    await readAgain();
    await keepFocus(v.id);
  }

  async function add(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (busy) return;
    busy = true;
    problem = null;
    failure = null;
    const body = { repository: repository.trim(), version: version.trim() };
    try {
      const { data } = await client.POST("/api/v1/admin/module-packages", {
        params: { header: { "Idempotency-Key": request.for(body) } },
        body,
        signal: bounded(signal),
      });
      request.settle();
      turn += 1;
      versions = [data, ...versions.filter((v) => v.id !== data.id)];
      adding = false;
      watch();
    } catch (error) {
      problem = asProblem(error);
      request.settle(problem);
      // It may be there although the answer was lost.
      if (problem.status === 0) void readAgain();
      else watch();
    } finally {
      busy = false;
    }
  }

  async function discard(v: ModulePackage): Promise<void> {
    if (busy) return;
    busy = true;
    failure = null;
    try {
      await client.DELETE("/api/v1/admin/module-packages/{id}", {
        params: { path: { id: v.id } },
        signal: bounded(signal),
      });
      turn += 1;
      versions = versions.filter((each) => each.id !== v.id);
    } catch (error) {
      failure = explain(error);
      await readAgain();
    } finally {
      busy = false;
    }
    watch();
    await keepFocus();
  }

  async function stop(v: ModulePackage): Promise<void> {
    if (busy) return;
    busy = true;
    refusal = failure = null;
    try {
      await client.DELETE("/api/v1/admin/module-packages/{id}/approval", {
        params: { path: { id: v.id } },
        signal: bounded(signal),
      });
      stopping = null;
      ctx.toast(
        v.running
          ? t.modules.stopped(nameOf(v))
          : t.modules.willNotStart(nameOf(v)),
      );
    } catch (error) {
      refusal = explain(error);
    } finally {
      busy = false;
    }
    await readAgain();
    if (!stopping) await keepFocus(v.id);
  }

  onDestroy(() => {
    clearTimeout(timer);
  });
</script>

<svelte:window onfocus={back} />
<svelte:document onvisibilitychange={back} />

<h2 class="type-title" tabindex="-1" bind:this={heading}>
  {t.admin.sections.modules}
</h2>
<p class="intro">{t.admin.intros.modules}</p>

{#if !managing}
  <div>
    <Button onclick={() => (managing = true)}>{t.modules.show}</Button>
  </div>
{:else}
  <Loaded {load}>
    <div class="card">
      <div>
        <div role="status">
          {#if restart}<p>{t.modules.restart}</p>{/if}
        </div>
        {#if versions.length === 0}
          <p class="muted">{t.modules.none}</p>
        {:else}
          <ul aria-label={t.modules.list}>
            {#each versions as v (v.id)}
              <li class="row" tabindex="-1" bind:this={rows[v.id]}>
                <div class="text">
                  <span class="type-body-strong">{nameOf(v)}</span>
                  {#if v.module_name}
                    <span class="type-meta muted">{v.repository}</span>
                  {/if}
                  <span>{stateOf(v)}</span>
                  {#if v.failure_detail}
                    <span class="type-meta muted">{v.failure_detail}</span>
                  {/if}
                </div>
                {#if v.state === "ready" || v.state === "retired"}
                  <Button
                    variant={v.state === "ready" ? "primary" : "secondary"}
                    aria-label={v.state === "ready"
                      ? t.modules.reviewOne(nameOf(v))
                      : v.last_approved
                        ? t.modules.startAgainOne(nameOf(v))
                        : t.modules.goBackTo(nameOf(v))}
                    loading={opening === v.id}
                    onclick={() => void review(v)}
                  >
                    {v.state === "ready"
                      ? t.modules.review
                      : v.last_approved
                        ? t.modules.startAgainMenu
                        : t.modules.goBackMenu}
                  </Button>
                {/if}
                {#if v.state === "approved"}
                  <Button
                    aria-label={t.modules.stopOne(nameOf(v))}
                    onclick={() => {
                      refusal = null;
                      stopping = v;
                    }}
                  >
                    {t.modules.stop}
                  </Button>
                {/if}
                {#if neverApproved(v)}
                  <Button
                    variant="quiet"
                    aria-label={t.modules.discardOne(nameOf(v))}
                    onclick={() => void discard(v)}
                  >
                    {t.modules.discard}
                  </Button>
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
      </div>
      {#if failure ?? unread}
        <p class="error" role="alert">{failure ?? unread}</p>
      {/if}
      <div>
        <Button
          onclick={() => {
            repository = version = "";
            problem = null;
            adding = true;
          }}
        >
          {t.modules.add}
        </Button>
      </div>
    </div>
  </Loaded>
{/if}

<Dialog
  bind:open={adding}
  title={t.modules.addTitle}
  description={t.modules.addAdvice}
  locked={busy}
>
  <form class="form" id="add-module" onsubmit={add}>
    <TextField
      label={t.modules.repository}
      description={t.modules.repositoryAdvice}
      bind:value={repository}
      pointer="/repository"
      {problem}
      autocapitalize="none"
      spellcheck={false}
      required
    />
    <TextField
      label={t.modules.version}
      description={t.modules.versionAdvice}
      bind:value={version}
      pointer="/version"
      {problem}
      autocapitalize="none"
      spellcheck={false}
      required
    />
    {#if formMessage(problem, ["/repository", "/version"])}
      <p class="error" role="alert">
        {formMessage(problem, ["/repository", "/version"])}
      </p>
    {/if}
  </form>
  {#snippet actions()}
    <Button disabled={busy} onclick={() => (adding = false)}>
      {t.common.cancel}
    </Button>
    <Button type="submit" form="add-module" variant="primary" loading={busy}>
      {t.modules.fetch}
    </Button>
  {/snippet}
</Dialog>

{#if reviewing}
  <ModuleReview
    {ctx}
    version={reviewing}
    {versions}
    onapproved={(v: ModulePackage) => void approved(v)}
    onrefused={() => void readAgain()}
    onclose={() => {
      reviewing = null;
      void keepFocus();
    }}
  />
{/if}

<Dialog
  bind:open={
    () => stopping !== null,
    (open) => {
      if (!open) {
        stopping = null;
        refusal = null;
      }
    }
  }
  title={t.modules.stopQuestion(stopping ? nameOf(stopping) : "")}
  description={t.modules.stopEffect}
  locked={busy}
>
  {#if refusal}<p class="error" role="alert">{refusal}</p>{/if}
  {#snippet actions()}
    <Button
      disabled={busy}
      onclick={() => {
        stopping = null;
        refusal = null;
      }}
    >
      {t.common.cancel}
    </Button>
    <Button
      variant="danger"
      loading={busy}
      onclick={() => {
        if (stopping) void stop(stopping);
      }}
    >
      {t.modules.stop}
    </Button>
  {/snippet}
</Dialog>

<style>
  .card,
  .form {
    display: grid;
    gap: var(--space-3);
  }

  ul {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
    padding-block: var(--space-3);
    border-block-end: 1px solid var(--line);
  }

  .row:last-child {
    border-block-end: none;
  }

  h2:focus,
  .row:focus {
    outline: none;
  }

  h2:focus-visible,
  .row:focus-visible {
    border-radius: var(--radius-sm);
    box-shadow: var(--focus-ring);
  }

  .text {
    display: grid;
    flex: 1 1 14rem;
    gap: var(--space-1);
    overflow-wrap: anywhere;
  }

  .card p,
  .form p {
    margin: 0;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }
</style>

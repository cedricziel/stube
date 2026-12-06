<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Select } from "@stube/ui";
  import { onDestroy } from "svelte";
  import { call, explain } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import type { ReindexRun, SearchSettings } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  /** How often a running reindex is checked. */
  const POLL_MS = 2000;
  const SIMPLE = "simple";

  let languages: string[] = $state([]);
  let language = $state(SIMPLE);
  /** The language as the server last confirmed it, to undo a refused change. */
  let confirmed = SIMPLE;
  let saving = $state(false);
  let failure: string | null = $state(null);
  let run = $state<ReindexRun | null>(null);
  let starting = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  /** Whether `r` has yet to end. */
  const active = (r: ReindexRun | null) =>
    r?.state === "queued" || r?.state === "running";
  const rebuilding = $derived(starting || active(run));
  /** `german` → "German"; the names are PostgreSQL text search configurations. */
  const labelOf = (name: string) =>
    name === SIMPLE
      ? "No stemming"
      : name.charAt(0).toUpperCase() + name.slice(1);
  const options = $derived(
    [SIMPLE, ...languages.filter((l) => l !== SIMPLE)].map((value) => ({
      value,
      label: labelOf(value),
    })),
  );

  /** `search.languages` from discovery; an older server without it offers no others. */
  async function advertised(): Promise<string[]> {
    try {
      const response = await ctx.api.fetch("/.well-known/stube", {
        signal: ctx.signal,
      });
      if (!response.ok) return [];
      const body = (await response.json()) as {
        search?: { languages?: string[] };
      };
      return body.search?.languages ?? [];
    } catch {
      return [];
    }
  }

  async function load(): Promise<void> {
    const [{ data }, offered] = await Promise.all([
      call<SearchSettings>(ctx.api, "GET", "/search/settings", {
        signal: ctx.signal,
      }),
      advertised(),
    ]);
    language = confirmed = data.language;
    languages = [...new Set([...offered, data.language])];
  }

  async function changeLanguage(value: string): Promise<void> {
    saving = true;
    failure = null;
    try {
      const { data } = await call<SearchSettings | undefined>(
        ctx.api,
        "PUT",
        "/search/settings",
        { body: { language: value }, signal: ctx.signal },
      );
      confirmed = value;
      if (data?.reindex) track(data.reindex);
      ctx.toast(
        `Search uses ${labelOf(value)} now. The search index is being rebuilt.`,
      );
    } catch (error) {
      language = confirmed;
      failure = explain(error);
    } finally {
      saving = false;
    }
  }

  async function reindex(): Promise<void> {
    starting = true;
    failure = null;
    try {
      const reply = await call<ReindexRun>(ctx.api, "POST", "/search/reindex", {
        signal: ctx.signal,
      });
      track(reply.data);
    } catch (error) {
      failure = explain(error);
    } finally {
      starting = false;
    }
  }

  /** Shows `next` and checks it again until it ends. */
  function track(next: ReindexRun): void {
    run = next;
    clearTimeout(timer);
    if (ctx.signal.aborted || !active(next)) return;
    timer = setTimeout(() => void check(next.id), POLL_MS);
  }

  async function check(id: string): Promise<void> {
    try {
      const reply = await call<ReindexRun>(
        ctx.api,
        "GET",
        `/search/reindex/${encodeURIComponent(id)}`,
        { signal: ctx.signal },
      );
      track(reply.data);
    } catch (error) {
      if (ctx.signal.aborted) return;
      // The run's state is unknown now; the person may start another one.
      run = null;
      failure = explain(error);
    }
  }

  onDestroy(() => {
    clearTimeout(timer);
  });
</script>

<h2 class="type-title">Search</h2>
<Loaded {load}>
  <div class="form">
    <div class="field">
      <Select
        label="Search language"
        {options}
        bind:value={language}
        disabled={saving}
        onchange={(value: string) => void changeLanguage(value)}
      />
      <p class="type-meta muted">
        Words match in all their forms in this language. Changing it rebuilds
        the search index.
      </p>
    </div>
    {#if failure}
      <p class="error" role="alert">{failure}</p>
    {/if}
    <div class="reindex">
      <Button
        disabled={rebuilding}
        loading={starting}
        onclick={() => void reindex()}
      >
        Rebuild search index
      </Button>
      <p class="type-meta" role="status">
        {#if rebuilding}
          Rebuilding the search index…
        {:else if run?.state === "completed"}
          The search index was rebuilt.
        {:else if run?.state === "failed"}
          Rebuilding the search index failed. Try again later.
        {/if}
      </p>
    </div>
  </div>
</Loaded>

<style>
  .form {
    display: grid;
    gap: var(--space-6);
    max-inline-size: 32rem;
  }

  .field {
    display: grid;
    gap: var(--space-2);
  }

  .field p,
  .reindex p {
    margin: 0;
  }

  .reindex {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-4);
    align-items: center;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    margin: 0;
    color: var(--danger);
  }
</style>

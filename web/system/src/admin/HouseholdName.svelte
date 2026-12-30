<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  import { apiClient, asProblem, formMessage } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

  let {
    ctx,
    onrenamed,
  }: { ctx: ModuleContext; onrenamed: (name: string) => void } = $props();

  let etag = "";
  let saved = $state("");
  let name = $state("");
  let problem: ProblemError | null = $state(null);
  let saving = $state(false);

  /** The problem's title, unless the field shows one of its errors. */
  const general = $derived(formMessage(problem, ["/name"]));

  async function load(): Promise<void> {
    const reply = await apiClient(ctx.api).GET("/api/v1/household", {
      signal: ctx.signal,
    });
    // After a conflicting change, an edited name stays for the next save.
    if (name === saved) name = reply.data.name;
    saved = reply.data.name;
    etag = reply.response.headers.get("ETag") ?? "";
  }

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const form = event.currentTarget as HTMLFormElement;
    if (saving || name === saved) return;
    saving = true;
    problem = null;
    const sent = name;
    try {
      const reply = await apiClient(ctx.api).PATCH("/api/v1/household", {
        params: { header: { "If-Match": etag } },
        body: { name: sent },
        signal: ctx.signal,
      });
      // Typing went on while the request ran: keep it for the next save.
      if (name === sent) name = reply.data.name;
      saved = reply.data.name;
      etag = reply.response.headers.get("ETag") ?? "";
      // The button goes away with the difference; keep the focus it had.
      if (name === saved && form.contains(document.activeElement))
        form.querySelector("input")?.focus();
      ctx.toast(t.overview.renamed);
      onrenamed(saved);
    } catch (error) {
      problem = asProblem(error);
      if (problem.type === "urn:stube:problem:precondition-failed")
        await load().catch(() => undefined);
    } finally {
      saving = false;
    }
  }
</script>

<Loaded {load}>
  <form class="card form" onsubmit={save}>
    <TextField
      label={t.overview.name}
      bind:value={name}
      pointer="/name"
      {problem}
      required
    />
    {#if general}
      <p class="error" role="alert">{general}</p>
    {/if}
    {#if saving || name !== saved}
      <div>
        <Button type="submit" variant="primary" loading={saving}>
          {t.common.save}
        </Button>
      </div>
    {/if}
  </form>
</Loaded>

<style>
  .form {
    display: grid;
    gap: var(--space-4);
  }

  p {
    margin: 0;
  }

  .error {
    color: var(--danger);
  }
</style>

<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  import { asProblem, call, formMessage } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import Backups from "./Backups.svelte";
  import type { Household } from "./api.ts";
  import { type Role } from "./roles.ts";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

  let { ctx }: { ctx: ModuleContext } = $props();

  let etag: string | null = null;
  let saved = "";
  let name = $state("");
  let problem: ProblemError | null = $state(null);
  let saving = $state(false);

  /** The problem's title, unless the field shows one of its errors. */
  const general = $derived(formMessage(problem, ["/name"]));

  async function load(): Promise<void> {
    const reply = await call<Household>(ctx.api, "GET", "/household", {
      signal: ctx.signal,
    });
    // After a conflicting change, an edited name stays for the next save.
    if (name === saved) name = reply.data.name;
    saved = reply.data.name;
    etag = reply.etag;
  }

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (saving || name === saved) return;
    saving = true;
    problem = null;
    const sent = name;
    try {
      const reply = await call<Household>(ctx.api, "PATCH", "/household", {
        body: { name: sent },
        headers: etag ? { "If-Match": etag } : {},
        signal: ctx.signal,
      });
      // Typing went on while the request ran: keep it for the next save.
      if (name === sent) name = reply.data.name;
      saved = reply.data.name;
      etag = reply.etag;
      ctx.toast(t.overview.renamed);
    } catch (error) {
      problem = asProblem(error);
      if (problem.type === "urn:stube:problem:precondition-failed")
        await load().catch(() => undefined);
    } finally {
      saving = false;
    }
  }
</script>

<h2 class="type-title">{t.admin.sections.overview}</h2>
<Loaded {load}>
  <form class="form" onsubmit={save}>
    <TextField
      label={t.overview.name}
      bind:value={name}
      pointer="/name"
      {problem}
      required
    />
    <p class="type-meta muted">
      {t.overview.yourRole(t.roles[ctx.session.role as Role])}
    </p>
    {#if general}
      <p class="error" role="alert">{general}</p>
    {/if}
    <div>
      <Button type="submit" variant="primary" loading={saving}>
        {t.common.save}
      </Button>
    </div>
  </form>
</Loaded>
<Backups {ctx} />

<style>
  .form {
    display: grid;
    gap: var(--space-4);
    max-inline-size: 28rem;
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

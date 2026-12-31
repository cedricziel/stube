<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  import { apiClient, asProblem, formMessage } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import type { Me } from "./api.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let { ctx }: { ctx: ModuleContext } = $props();

  let etag = "";
  let saved: Me | null = null;
  let username = $state("");
  let displayName = $state("");
  let problem = $state<ProblemError | null>(null);
  let saving = $state(false);

  const FIELDS = ["/username", "/display_name"];
  /** The problem's title, unless a field shows one of its errors. */
  // Changing one's own profile conflicts only over the username.
  const taken = $derived(
    problem?.type === "urn:stube:problem:conflict"
      ? t.profile.usernameTaken
      : undefined,
  );
  const general = $derived(taken ? null : formMessage(problem, FIELDS));

  /** Shows the server's version; with `keepEdits`, only in fields the person has not edited. */
  function show(me: Me, tag: string | null, keepEdits = false): void {
    if (!keepEdits || username === saved?.username) username = me.username;
    if (!keepEdits || displayName === saved?.display_name)
      displayName = me.display_name;
    saved = me;
    etag = tag ?? "";
  }

  async function load(): Promise<Me> {
    const reply = await apiClient(ctx.api).GET("/api/v1/me", {
      signal: ctx.signal,
    });
    show(reply.data, reply.response.headers.get("ETag"), saved !== null);
    return reply.data;
  }

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (!saved || saving) return;
    const patch: Record<string, string> = {};
    if (username !== saved.username) patch["username"] = username;
    if (displayName !== saved.display_name) patch["display_name"] = displayName;
    if (Object.keys(patch).length === 0) return;
    saving = true;
    problem = null;
    try {
      const reply = await apiClient(ctx.api).PATCH("/api/v1/me", {
        params: { header: { "If-Match": etag } },
        body: patch,
        signal: ctx.signal,
      });
      show(reply.data, reply.response.headers.get("ETag"));
      ctx.toast(t.profile.saved);
    } catch (error) {
      problem = asProblem(error);
      // Changed elsewhere: take the new version, keep the edits, and let the person save again.
      if (problem.type === "urn:stube:problem:precondition-failed")
        await load().catch(() => undefined);
    } finally {
      saving = false;
    }
  }
</script>

<h2 class="type-title">{t.settings.sections.profile}</h2>
<p class="intro type-body">{t.profile.intro}</p>
<Loaded {load}>
  {#snippet children(me: Me)}
    <form class="form card" onsubmit={save}>
      <TextField
        label={t.profile.displayName}
        bind:value={displayName}
        pointer="/display_name"
        {problem}
        required
      />
      <TextField
        label={t.profile.username}
        bind:value={username}
        error={taken}
        pointer="/username"
        {problem}
        required
        autocomplete="username"
      />
      <TextField
        label={t.profile.email}
        type="email"
        value={me.email ?? ""}
        readonly
        description={me.email_verified
          ? t.profile.verified
          : t.profile.unverified}
      />
      {#if general}
        <p class="error" role="alert">{general}</p>
      {/if}
      <div>
        <Button type="submit" variant="primary" loading={saving}>
          {t.common.save}
        </Button>
      </div>
    </form>
  {/snippet}
</Loaded>

<style>
  .form {
    display: grid;
    gap: var(--space-4);
  }

  .error {
    margin: 0;
    color: var(--danger);
  }
</style>

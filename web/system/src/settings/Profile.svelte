<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  import { asProblem, call } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import type { Me } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  let etag: string | null = null;
  let saved: Me | null = null;
  let username = $state("");
  let displayName = $state("");
  let problem: ProblemError | null = $state(null);
  let saving = $state(false);

  const FIELDS = ["/username", "/display_name"];
  /** The problem's title, unless a field shows one of its errors. */
  const general = $derived.by(() =>
    problem?.errors.some((e) => FIELDS.includes(e.pointer))
      ? null
      : problem?.title,
  );

  /** Shows the server's version; with `keepEdits`, only in fields the person has not edited. */
  function show(me: Me, tag: string | null, keepEdits = false): void {
    if (!keepEdits || username === saved?.username) username = me.username;
    if (!keepEdits || displayName === saved?.display_name)
      displayName = me.display_name;
    saved = me;
    etag = tag;
  }

  async function load(): Promise<Me> {
    const reply = await call<Me>(ctx.api, "GET", "/me", {
      signal: ctx.signal,
    });
    show(reply.data, reply.etag, saved !== null);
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
      const reply = await call<Me>(ctx.api, "PATCH", "/me", {
        body: patch,
        headers: etag ? { "If-Match": etag } : {},
        signal: ctx.signal,
      });
      show(reply.data, reply.etag);
      ctx.toast("Profile saved.");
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

<h2 class="type-title">Profile</h2>
<Loaded {load}>
  {#snippet children(me: Me)}
    <form class="form" onsubmit={save}>
      <TextField
        label="Display name"
        bind:value={displayName}
        pointer="/display_name"
        {problem}
        required
      />
      <TextField
        label="Username"
        bind:value={username}
        pointer="/username"
        {problem}
        required
        autocomplete="username"
      />
      <TextField
        label="Email"
        type="email"
        value={me.email ?? ""}
        readonly
        description={me.email_verified
          ? "Verified."
          : "Not verified. Your household admin can change it."}
      />
      {#if general}
        <p class="error" role="alert">{general}</p>
      {/if}
      <div>
        <Button type="submit" variant="primary" loading={saving}>Save</Button>
      </div>
    </form>
  {/snippet}
</Loaded>

<style>
  .form {
    display: grid;
    gap: var(--space-4);
    max-inline-size: 28rem;
  }

  .error {
    margin: 0;
    color: var(--danger);
  }
</style>

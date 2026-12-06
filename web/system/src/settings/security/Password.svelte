<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  import { asProblem, call } from "../../api.ts";
  import Loaded from "../../Loaded.svelte";
  import type { Me } from "../api.ts";
  import { grouped, newSecret, otpauthUri } from "./totp.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  let password = $state("");
  let code = $state("");
  /** Kept until the password is saved, so the app the person set up keeps matching. */
  let secret = $state(newSecret());
  let saving = $state(false);
  let problem: ProblemError | null = $state(null);

  const FIELDS = ["/password", "/totp_code", "/totp_secret"];
  const general = $derived.by(() =>
    problem?.errors.some((e) => FIELDS.includes(e.pointer))
      ? null
      : (problem?.detail ?? problem?.title),
  );

  async function load(): Promise<Me> {
    return (await call<Me>(ctx.api, "GET", "/me", { signal: ctx.signal })).data;
  }

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (saving) return;
    saving = true;
    problem = null;
    try {
      await call(ctx.api, "PUT", "/me/password", {
        body: { password, totp_secret: secret, totp_code: code.trim() },
        signal: ctx.signal,
      });
      password = "";
      code = "";
      secret = newSecret();
      ctx.toast("Password and authenticator saved.");
    } catch (error) {
      problem = asProblem(error);
    } finally {
      saving = false;
    }
  }
</script>

<section aria-labelledby="password-heading">
  <h3 id="password-heading" class="type-heading">Password and authenticator</h3>
  <p class="muted">
    A password always comes with a code from an authenticator app. Setting one
    replaces the password and authenticator you had.
  </p>
  <Loaded {load}>
    {#snippet children(me: Me)}
      <form class="form" onsubmit={save}>
        <TextField
          label="New password"
          type="password"
          bind:value={password}
          pointer="/password"
          {problem}
          autocomplete="new-password"
          required
        />
        <TextField
          label="Setup key"
          value={grouped(secret)}
          readonly
          pointer="/totp_secret"
          {problem}
          description="Add this key to your authenticator app, or open the link on this device."
        />
        <a class="link" href={otpauthUri(me.username, secret)}>
          Open in an authenticator app
        </a>
        <TextField
          label="Code from the app"
          bind:value={code}
          pointer="/totp_code"
          {problem}
          inputmode="numeric"
          autocomplete="one-time-code"
          required
        />
        {#if general}
          <p class="error" role="alert">{general}</p>
        {/if}
        <div>
          <Button type="submit" loading={saving}>Set password</Button>
        </div>
      </form>
    {/snippet}
  </Loaded>
</section>

<style>
  section {
    display: grid;
    gap: var(--space-3);
  }

  h3,
  p {
    margin: 0;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }

  .form {
    display: grid;
    gap: var(--space-4);
    max-inline-size: 28rem;
  }

  .link {
    color: var(--accent-ink);
  }
</style>

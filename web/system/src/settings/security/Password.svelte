<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  import { tick, untrack } from "svelte";
  import { asProblem, call, formMessage } from "../../api.ts";
  import type { Me } from "../api.ts";
  import { grouped, newSecret, otpauthUri } from "./totp.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  let password = $state("");
  let repeat = $state("");
  let mismatch: string | undefined = $state();
  /** Saved: the key is in use, so it is not offered for another app. */
  let done = $state(false);
  /** The authenticator entry's account: the username once `/me` answers. */
  let account = $state(untrack(() => ctx.session.displayName));
  $effect(() => {
    call<Me>(ctx.api, "GET", "/me", { signal: ctx.signal }).then(
      ({ data }) => (account = data.username),
      () => undefined,
    );
  });
  let code = $state("");
  /**
   * Made only on request, and gone with this view. Kept until the password is
   * saved, so the app the person set up keeps matching.
   */
  let secret: string | null = $state(null);
  let form: HTMLFormElement | undefined = $state();
  let saving = $state(false);
  let problem: ProblemError | null = $state(null);

  const FIELDS = ["/password", "/totp_code", "/totp_secret"];
  const general = $derived(formMessage(problem, FIELDS));

  async function setUp(): Promise<void> {
    secret = newSecret();
    done = false;
    await tick();
    form?.querySelector("input")?.focus();
  }

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (saving || !secret) return;
    mismatch = password === repeat ? undefined : "The passwords differ.";
    if (mismatch) return;
    saving = true;
    problem = null;
    try {
      await call(ctx.api, "PUT", "/me/password", {
        body: { password, totp_secret: secret, totp_code: code.trim() },
        signal: ctx.signal,
      });
      password = repeat = code = "";
      secret = null;
      done = true;
      ctx.toast("Password and authenticator saved.");
    } catch (error) {
      problem = asProblem(error);
    } finally {
      saving = false;
    }
  }
</script>

<section class="card" aria-labelledby="password-heading">
  <h3 id="password-heading" class="type-heading">Password and authenticator</h3>
  <p class="muted">
    A password always comes with a code from an authenticator app. Setting one
    replaces the password and authenticator you had.
  </p>
  {#if !secret}
    {#if done}
      <p>Your password and authenticator are set.</p>
    {/if}
    <div>
      <Button onclick={setUp}>Set up authenticator app</Button>
    </div>
  {:else}
    <form class="form" bind:this={form} onsubmit={save}>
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
        label="Repeat password"
        type="password"
        bind:value={repeat}
        error={mismatch}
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
      <a class="link" href={otpauthUri(account, secret)}>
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
  {/if}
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

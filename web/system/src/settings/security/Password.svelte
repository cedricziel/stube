<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  import { tick, untrack } from "svelte";
  import { apiClient, asProblem, copyText, formMessage } from "../../api.ts";
  import QrCode from "./QrCode.svelte";
  import { grouped, newSecret, otpauthUri } from "./totp.ts";
  import { texts } from "../../texts/index.ts";

  const t = texts();

  let { ctx }: { ctx: ModuleContext } = $props();
  const id = $props.id();

  let password = $state("");
  let repeat = $state("");
  let mismatch: string | undefined = $state();
  /** Saved: the key is in use, so it is not offered for another app. */
  let done = $state(false);
  /** The authenticator entry's account: the username once `/me` answers. */
  let account = $state(untrack(() => ctx.session.displayName));
  /** Whether a password already signs in; unknown until `/me` answers. */
  let hasPassword: boolean | undefined = $state();
  $effect(() => {
    apiClient(ctx.api)
      .GET("/api/v1/me", { signal: ctx.signal })
      .then(
        ({ data }) => {
          account = data.username;
          hasPassword = data.password_sign_in ?? false;
        },
        () => (hasPassword = false),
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
  const keyProblem = $derived.by(
    () => problem?.errors.find((e) => e.pointer === "/totp_secret")?.detail,
  );

  async function setUp(): Promise<void> {
    secret = newSecret();
    done = false;
    await tick();
    form?.querySelector("input")?.focus();
  }

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (saving || !secret) return;
    mismatch = password === repeat ? undefined : t.password.differ;
    if (mismatch) return;
    saving = true;
    problem = null;
    try {
      await apiClient(ctx.api).PUT("/api/v1/me/password", {
        body: { password, totp_secret: secret, totp_code: code.trim() },
        signal: ctx.signal,
      });
      password = repeat = code = "";
      secret = null;
      done = true;
      hasPassword = true;
      ctx.toast(t.password.saved);
    } catch (error) {
      problem = asProblem(error);
    } finally {
      saving = false;
    }
  }
</script>

<section class="card" aria-labelledby="password-heading">
  <h3 id="password-heading" class="type-heading">{t.password.title}</h3>
  <p class="muted">
    {t.password.intro}
  </p>
  {#if !secret}
    {#if done}
      <p>{t.password.done}</p>
    {/if}
    {#if hasPassword !== undefined}
      <div>
        <Button onclick={setUp}>
          {hasPassword ? t.password.change : t.password.setUp}
        </Button>
      </div>
    {/if}
  {:else}
    <form class="form" bind:this={form} onsubmit={save}>
      <TextField
        label={t.password.new}
        type="password"
        bind:value={password}
        pointer="/password"
        {problem}
        autocomplete="new-password"
        required
      />
      <TextField
        label={t.password.repeat}
        type="password"
        bind:value={repeat}
        error={mismatch}
        autocomplete="new-password"
        required
      />
      <p>
        {t.password.scan}
      </p>
      <div class="authenticator">
        <QrCode text={otpauthUri(account, secret)} />
        <a class="link" href={otpauthUri(account, secret)}>
          {t.password.openApp}
        </a>
        <!-- Text, not a field: a field would cut the key off on a phone. -->
        <div role="group" aria-labelledby="{id}-key">
          <span id="{id}-key" class="type-label">{t.password.key}</span>
          <code class="key">{grouped(secret)}</code>
          {#if keyProblem}
            <p class="error" role="alert">{keyProblem}</p>
          {/if}
        </div>
        <div>
          <Button
            variant="quiet"
            onclick={() =>
              copyText(ctx, secret ?? "", {
                copied: t.password.keyCopied,
                failed: t.password.keyCopyFailed,
              })}
          >
            {t.password.copyKey}
          </Button>
        </div>
      </div>
      <TextField
        label={t.password.code}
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
        <Button type="submit" loading={saving}>{t.password.set}</Button>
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

  /* Wraps between the groups of four. */
  .key {
    display: block;
    font: var(--type-code);
    user-select: all;
  }

  .authenticator {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  /* Nobody can scan their own screen: on a phone the link comes first. */
  @media (pointer: coarse) {
    .link {
      order: -1;
    }
  }
</style>

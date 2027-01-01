<script lang="ts">
  import { Button, Checkbox, Dialog } from "@stube/ui";
  import { apiClient, asProblem } from "../api.ts";
  import { dateTime } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import type { SessionItem } from "./api.ts";
  import type { SettingsContext } from "./appearance.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let { ctx }: { ctx: SettingsContext } = $props();

  let sessions: SessionItem[] = $state([]);
  /** Ids of sessions being signed out. */
  let ending: ReadonlySet<string> = $state(new Set());
  let failure: string | null = $state(null);
  /** The "Sign out everywhere" confirmation. */
  let asking = $state(false);
  let keepCurrent = $state(true);
  let revokeCredentials = $state(false);
  /** Notes with text that only this device has. */
  let unsaved = $state(0);
  let busy = $state(false);
  let refusal: string | null = $state(null);

  async function load(): Promise<void> {
    sessions = (
      await apiClient(ctx.api).GET("/api/v1/me/sessions", {
        signal: ctx.signal,
      })
    ).data.items;
  }

  let selected = $state<SessionItem | null>(null);

  function details(session: SessionItem): string {
    return [
      session.household,
      session.ip,
      t.sessions.signedIn(dateTime(ctx.session, session.created_at)),
      session.last_used_at &&
        t.sessions.lastUsed(dateTime(ctx.session, session.last_used_at)),
    ]
      .filter(Boolean)
      .join(" · ");
  }

  async function end(session: SessionItem): Promise<void> {
    selected = null;
    ending = new Set([...ending, session.id]);
    failure = null;
    try {
      await apiClient(ctx.api).DELETE("/api/v1/me/sessions/{id}", {
        params: { path: { id: session.id } },
        signal: ctx.signal,
      });
      sessions = sessions.filter((s) => s.id !== session.id);
      ctx.toast(t.sessions.signedOut(session.client));
    } catch (error) {
      failure = asProblem(error).title;
    } finally {
      ending = new Set([...ending].filter((id) => id !== session.id));
    }
  }

  async function ask(): Promise<void> {
    const found = await ctx.account?.unsaved();
    unsaved = found ? found.here + found.elsewhere : 0;
    keepCurrent = true;
    revokeCredentials = false;
    refusal = null;
    asking = true;
  }

  async function endAll(): Promise<void> {
    busy = true;
    refusal = null;
    const end = async (): Promise<void> => {
      await apiClient(ctx.api).POST("/api/v1/me/sign-out", {
        body: {
          keep_current: keepCurrent,
          revoke_app_credentials: revokeCredentials,
        },
        signal: ctx.signal,
      });
      asking = false;
    };
    try {
      if (!keepCurrent && ctx.account) {
        // Only text that the dialog spoke of.
        await ctx.account.signOut({ forget: unsaved > 0, first: end });
        return;
      }
      await end();
      ctx.toast(t.sessions.othersSignedOut);
      sessions = sessions.filter((s) => s.current);
    } catch (error) {
      refusal = asProblem(error).title;
    } finally {
      busy = false;
    }
  }
</script>

<h2 class="type-title">{t.settings.sections.sessions}</h2>
<p class="intro type-body">{t.sessions.intro}</p>
<Loaded {load}>
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
  <ul class="list card">
    {#each sessions as session (session.id)}
      <li class="row">
        <div class="text">
          <span class="type-body-strong">{session.client}</span>
          {#if session.current}
            <span class="badge type-label">{t.sessions.thisDevice}</span>
          {/if}
          <span class="type-meta muted">
            {details(session)}
          </span>
        </div>
        {#if !session.current}
          <Button
            loading={ending.has(session.id)}
            aria-label={t.sessions.signOutOf(session.client)}
            onclick={() => {
              selected = session;
            }}
          >
            {t.sessions.signOut}
          </Button>
        {/if}
      </li>
    {/each}
  </ul>
  <div class="card">
    <p class="type-body">
      {t.sessions.everywhereAdvice}
    </p>
    <div>
      <Button onclick={() => void ask()}>{t.sessions.everywhere}</Button>
    </div>
  </div>
</Loaded>

{#if selected}
  {const session = $derived(selected)}
  <Dialog
    open
    title={t.sessions.signOutQuestion(session.client)}
    description={details(session)}
    onclose={() => {
      selected = null;
    }}
  >
    {#snippet actions()}
      <Button
        onclick={() => {
          selected = null;
        }}
      >
        {t.common.cancel}
      </Button>
      <Button variant="danger" onclick={() => void end(session)}>
        {t.sessions.signOut}
      </Button>
    {/snippet}
  </Dialog>
{/if}

<Dialog
  bind:open={asking}
  title={t.sessions.everywhereQuestion}
  description={t.sessions.everywhereEffect}
>
  <div class="choices">
    <Checkbox label={t.sessions.keepThis} bind:checked={keepCurrent} />
    <Checkbox
      label={t.sessions.revokeToo}
      description={t.sessions.revokeTooAdvice}
      bind:checked={revokeCredentials}
    />
    {#if unsaved && !keepCurrent}
      <p class="type-body" role="status">{t.sessions.unsaved(unsaved)}</p>
    {/if}
    {#if refusal}
      <p class="error" role="alert">{refusal}</p>
    {/if}
  </div>
  {#snippet actions()}
    <Button
      onclick={() => {
        asking = false;
      }}
    >
      {t.common.cancel}
    </Button>
    <Button variant="danger" loading={busy} onclick={() => void endAll()}>
      {unsaved && !keepCurrent
        ? t.sessions.signOutAndDelete
        : t.sessions.signOut}
    </Button>
  {/snippet}
</Dialog>

<style>
  .choices p {
    margin: 0;
  }

  .card p {
    margin: 0;
  }

  .choices {
    display: grid;
    gap: var(--space-3);
  }

  .list {
    display: grid;
    margin: 0;
    padding-block: 0;
    list-style: none;
  }

  .row {
    display: flex;
    gap: var(--space-4);
    align-items: center;
    justify-content: space-between;
    padding-block: var(--space-3);
    border-block-end: 1px solid var(--line);
  }

  .row > :global(button) {
    flex-shrink: 0;
  }

  .text {
    display: grid;
    gap: var(--space-1);
  }

  .muted {
    color: var(--ink-muted);
  }

  .badge {
    justify-self: start;
    padding-inline: var(--space-2);
    border-radius: var(--radius-full);
    background: var(--accent-soft);
    color: var(--accent-ink);
  }

  .error {
    margin: 0;
    color: var(--danger);
  }
</style>

<script lang="ts">
  import { Button, Checkbox, Dialog } from "@stube/ui";
  import { asProblem, call, listAll } from "../api.ts";
  import { dateTime } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import type { SessionItem } from "./api.ts";
  import type { SettingsContext } from "./appearance.ts";

  let { ctx }: { ctx: SettingsContext } = $props();

  let sessions: SessionItem[] = $state([]);
  /** Ids of sessions being signed out. */
  let ending: ReadonlySet<string> = $state(new Set());
  let failure: string | null = $state(null);
  /** The "Sign out everywhere" confirmation. */
  let asking = $state(false);
  let keepCurrent = $state(true);
  let revokeCredentials = $state(false);
  let busy = $state(false);
  let refusal: string | null = $state(null);

  async function load(): Promise<void> {
    sessions = await listAll<SessionItem>(ctx.api, "/me/sessions", ctx.signal);
  }

  let selected = $state<SessionItem | null>(null);

  function details(session: SessionItem): string {
    return [
      session.household,
      session.ip,
      `signed in ${dateTime(ctx.session, session.created_at)}`,
      session.last_used_at &&
        `last used ${dateTime(ctx.session, session.last_used_at)}`,
    ]
      .filter(Boolean)
      .join(" · ");
  }

  async function end(session: SessionItem): Promise<void> {
    selected = null;
    ending = new Set([...ending, session.id]);
    failure = null;
    try {
      await call(
        ctx.api,
        "DELETE",
        `/me/sessions/${encodeURIComponent(session.id)}`,
        { signal: ctx.signal },
      );
      sessions = sessions.filter((s) => s.id !== session.id);
      ctx.toast(`${session.client} was signed out.`);
    } catch (error) {
      failure = asProblem(error).title;
    } finally {
      ending = new Set([...ending].filter((id) => id !== session.id));
    }
  }

  function ask(): void {
    keepCurrent = true;
    revokeCredentials = false;
    refusal = null;
    asking = true;
  }

  async function endAll(): Promise<void> {
    busy = true;
    refusal = null;
    try {
      await call(ctx.api, "POST", "/me/sign-out", {
        body: {
          keep_current: keepCurrent,
          revoke_app_credentials: revokeCredentials,
        },
        signal: ctx.signal,
      });
      asking = false;
      if (!keepCurrent) {
        await ctx.account?.signOut();
        return;
      }
      ctx.toast("Your other devices were signed out.");
      sessions = sessions.filter((s) => s.current);
    } catch (error) {
      refusal = asProblem(error).title;
    } finally {
      busy = false;
    }
  }
</script>

<h2 class="type-title">Sessions and devices</h2>
<p class="intro type-body">Where you are signed in right now.</p>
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
            <span class="badge type-label">This device</span>
          {/if}
          <span class="type-meta muted">
            {details(session)}
          </span>
        </div>
        {#if !session.current}
          <Button
            loading={ending.has(session.id)}
            aria-label="Sign out {session.client}"
            onclick={() => {
              selected = session;
            }}
          >
            Sign out
          </Button>
        {/if}
      </li>
    {/each}
  </ul>
  <div class="card">
    <p class="type-body">
      Sign out your other devices at once. You choose whether this one stays
      signed in.
    </p>
    <div>
      <Button onclick={ask}>Sign out everywhere</Button>
    </div>
  </div>
</Loaded>

{#if selected}
  {@const session = selected}
  <Dialog
    open
    title={`Sign out ${session.client}?`}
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
        Cancel
      </Button>
      <Button variant="danger" onclick={() => void end(session)}>
        Sign out
      </Button>
    {/snippet}
  </Dialog>
{/if}

<Dialog
  bind:open={asking}
  title="Sign out everywhere?"
  description="Browsers, apps, phone backup and connected assistants have to sign in again."
>
  <div class="choices">
    <Checkbox label="Keep this device signed in" bind:checked={keepCurrent} />
    <Checkbox
      label="Also revoke app passwords and access tokens"
      description="Otherwise they keep working."
      bind:checked={revokeCredentials}
    />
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
      Cancel
    </Button>
    <Button variant="danger" loading={busy} onclick={() => void endAll()}>
      Sign out
    </Button>
  {/snippet}
</Dialog>

<style>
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

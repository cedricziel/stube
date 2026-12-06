<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { asProblem, call, listAll } from "../api.ts";
  import { dateTime } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import type { SessionItem } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  let sessions: SessionItem[] = $state([]);
  let ending: string | null = $state(null);
  let failure: string | null = $state(null);

  async function load(): Promise<void> {
    sessions = await listAll<SessionItem>(ctx.api, "/me/sessions");
  }

  async function end(session: SessionItem): Promise<void> {
    ending = session.id;
    failure = null;
    try {
      await call(
        ctx.api,
        "DELETE",
        `/me/sessions/${encodeURIComponent(session.id)}`,
      );
      sessions = sessions.filter((s) => s.id !== session.id);
      ctx.toast(`${session.client} was signed out.`);
    } catch (error) {
      failure = asProblem(error).title;
    } finally {
      ending = null;
    }
  }
</script>

<h2 class="type-title">Sessions and devices</h2>
<Loaded {load}>
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
  <ul class="list">
    {#each sessions as session (session.id)}
      <li class="row">
        <div class="text">
          <span class="type-body-strong">{session.client}</span>
          {#if session.current}
            <span class="badge type-label">This device</span>
          {/if}
          <span class="type-meta muted">
            {[
              session.household,
              session.ip,
              `signed in ${dateTime(ctx.session, session.created_at)}`,
              session.last_used_at &&
                `last used ${dateTime(ctx.session, session.last_used_at)}`,
            ]
              .filter(Boolean)
              .join(" · ")}
          </span>
        </div>
        {#if !session.current}
          <Button
            loading={ending === session.id}
            aria-label="Sign out {session.client}"
            onclick={() => void end(session)}
          >
            Sign out
          </Button>
        {/if}
      </li>
    {/each}
  </ul>
</Loaded>

<style>
  .list {
    display: grid;
    margin: 0;
    padding: 0;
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

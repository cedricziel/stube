<script lang="ts">
  import { onMount, tick } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  let { ctx }: { ctx: ModuleContext } = $props();
  interface Contact {
    href: string;
    revision: string;
    name: string;
    phone: string | null;
  }
  const base = "/api/contacts/v1/cards";
  let contacts = $state.raw<Contact[]>([]);
  let query = $state("");
  let status = $state<"loading" | "ready" | "failed" | "denied">("loading");
  let generation = 0;
  const digits = (s: string) => s.replace(/\D/g, "");
  const results = $derived.by(() => {
    const term = query.trim().toLocaleLowerCase();
    const number = digits(term);
    return contacts.filter(
      (c) =>
        c.name.toLocaleLowerCase().includes(term) ||
        (number && digits(c.phone ?? "").includes(number)),
    );
  });
  let editing = $state<Contact | null>();
  let name = $state("");
  let phone = $state("");
  let saving = $state(false);
  let retry = $state<{ key: string; started: number }>();
  let notice = $state("");
  let form: HTMLFormElement | undefined = $state();
  let section: HTMLElement;
  async function edit(contact: Contact | null) {
    editing = contact;
    name = contact?.name ?? "";
    phone = contact?.phone ?? "";
    notice = "";
    await tick();
    form?.querySelector("input")?.focus();
  }
  function close() {
    editing = undefined;
    retry = undefined;
    name = "";
    phone = "";
    notice = "";
  }
  async function save() {
    if (editing === undefined || saving || status !== "ready") return;
    const input = editing
      ? { href: editing.href, revision: editing.revision, phone: phone.trim() }
      : { name: name.trim(), phone: phone.trim() };
    const attempt = retry ?? { key: crypto.randomUUID(), started: Date.now() };
    // The gateway forgets keys after 24 hours. Leave a margin for delivery.
    if (retry && Date.now() - attempt.started >= 23 * 60 * 60 * 1000) {
      close();
      query = "";
      notice =
        "This save is too old to retry. Check the list before saving again.";
      await refresh();
      return;
    }
    notice = "";
    saving = true;
    try {
      const response = await ctx.api.fetch(editing ? base + "/phone" : base, {
        method: editing ? "PUT" : "POST",
        signal: ctx.signal,
        headers: {
          "Content-Type": "application/json",
          "Idempotency-Key": '"' + attempt.key + '"',
        },
        body: JSON.stringify(input),
      });
      if (ctx.signal.aborted) return;
      if ([401, 403, 404].includes(response.status)) {
        clear();
        return;
      }
      if (response.status === 412) {
        close();
        notice =
          "This contact changed elsewhere. Check the latest number before editing again.";
      } else if (response.status === 400 || response.status === 422) {
        retry = undefined;
        notice =
          "Check the name and phone number. Use digits and standard phone punctuation.";
        return;
      } else if (response.status === 507) {
        retry = undefined;
        notice = "The household address book is full.";
        return;
      } else if (!response.ok) {
        throw new Error();
      } else {
        close();
        query = "";
        notice = "Contact saved.";
      }
      await refresh();
    } catch {
      if (!ctx.signal.aborted) {
        retry = attempt;
        notice = "Couldn’t confirm the save. Retry to check the same change.";
      }
    } finally {
      saving = false;
    }
  }
  function clear() {
    close();
    generation++;
    contacts = [];
    query = "";
    status = "denied";
  }
  async function refresh() {
    if (status === "denied") return;
    const current = ++generation;
    status = "loading";
    contacts = [];
    const rows: Contact[] = [];
    try {
      let path = base;
      while (path) {
        const res = await ctx.api.fetch(path, { signal: ctx.signal });
        if ([401, 403, 404].includes(res.status)) {
          clear();
          return;
        }
        if (!res.ok) throw new Error();
        const page = (await res.json()) as {
          items: Contact[];
          next_cursor: string | null;
        };
        if (current !== generation) return;
        rows.push(...page.items);
        path = page.next_cursor
          ? base + "?cursor=" + encodeURIComponent(page.next_cursor)
          : "";
      }
      contacts = rows.sort((a, b) => a.name.localeCompare(b.name));
      status = "ready";
    } catch {
      if (current === generation) status = "failed";
    }
  }
  /** Settings owns app passwords, so this window never handles one. */
  function connectPhone() {
    ctx
      .openModule("system:settings", "/app-passwords?connect=contacts")
      .catch((error: unknown) => {
        // The host already told the person about its window limit.
        if ((error as Error).name === "QuotaExceededError") return;
        ctx.toast(
          "Open Settings on the web and choose App passwords and tokens.",
          { kind: "error" },
        );
      });
  }
  onMount(() => {
    ctx.signal.addEventListener("abort", clear);
    let focused = ctx.window.focused;
    const stop = ctx.window.onStateChange((win) => {
      if (!saving && !focused && win.focused) void refresh();
      focused = win.focused;
    });
    void refresh();
    return () => {
      stop();
      ctx.signal.removeEventListener("abort", clear);
      clear();
    };
  });
</script>

<svelte:document
  onvisibilitychange={() => {
    if (!saving && !document.hidden) void refresh();
  }}
/>
<section bind:this={section} aria-label="Household contacts">
  <header>
    <h2>Contacts</h2>
    {#if status === "ready" && editing === undefined}<Button
        variant="quiet"
        onclick={connectPhone}
      >
        Connect a phone
      </Button>{/if}
    {#if status !== "denied" && !saving}<Button onclick={() => void refresh()}>
        Refresh
      </Button>{/if}
  </header>
  {#if status === "denied"}
    <p role="alert">You no longer have access to these contacts.</p>
  {:else}
    <p>Shared with everyone in this household except guests.</p>
    {#if notice}<p role="status">{notice}</p>{/if}
    {#if editing !== undefined && status === "ready"}
      <form
        bind:this={form}
        onsubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        {#if editing}<strong>First number for <bdi>{editing.name}</bdi></strong>
        {:else}<TextField
            label="Name"
            required
            maxlength={128}
            autocomplete="off"
            disabled={saving || !!retry}
            bind:value={name}
          />{/if}
        <TextField
          label="Phone number"
          type="tel"
          required
          maxlength={64}
          autocomplete="off"
          disabled={saving || !!retry}
          bind:value={phone}
        />
        <div class="actions">
          <Button
            disabled={saving}
            onclick={() => {
              close();
              void tick().then(() => section.querySelector("input")?.focus());
            }}
          >
            Cancel
          </Button>
          <Button variant="primary" type="submit" disabled={saving}>
            {saving
              ? "Saving…"
              : retry
                ? "Retry save"
                : editing
                  ? "Save number"
                  : "Share contact"}
          </Button>
        </div>
      </form>
    {:else}
      <TextField
        type="search"
        label="Find by name or number"
        bind:value={query}
        autocomplete="off"
      />
      {#if status === "ready"}<div class="actions">
          <Button variant="primary" onclick={() => void edit(null)}>
            New contact
          </Button>
        </div>{/if}
    {/if}
    {#if status === "failed"}<p role="alert">
        Couldn’t load contacts. Try Refresh.
      </p>
    {:else if status === "loading"}<p role="status">Loading contacts…</p>
    {:else if editing === undefined}
      {#if !results.length}<p role="status">
          {contacts.length
            ? "No matching contacts."
            : "No shared contacts yet."}
        </p>
      {:else}
        <ul>
          {#each results as contact (contact.href)}
            <li>
              <span>
                <strong><bdi>{contact.name}</bdi></strong><bdi>
                  {contact.phone ?? "No phone number"}
                </bdi>
              </span>
              <Button
                aria-label={"Edit number for " + contact.name}
                onclick={() => void edit(contact)}
              >
                Edit
              </Button>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  {/if}
</section>

<style>
  section {
    box-sizing: border-box;
    height: 100%;
    overflow: auto;
    padding: var(--space-4);
    font: var(--type-body);
    color: var(--ink);
    background: var(--surface);
    overflow-wrap: anywhere;
  }
  form {
    display: grid;
    gap: var(--space-3);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-top: var(--space-3);
  }
  span {
    flex: 1;
    min-width: 0;
  }
  header,
  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
  h2 {
    margin: 0;
    font: var(--type-title);
  }
  ul {
    list-style: none;
    padding: 0;
  }
  li {
    border-top: 1px solid var(--line);
    padding-block: var(--space-3);
  }
  strong {
    display: block;
  }
</style>

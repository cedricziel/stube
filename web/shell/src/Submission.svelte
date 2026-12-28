<script lang="ts">
  import { Button, ProgressBar, TextField } from "@stube/ui";
  import { onDestroy, onMount } from "svelte";
  import Mark from "./apps/Mark.svelte";
  import {
    BusyRequest,
    ClosedRequest,
    FullRequest,
    RejectedFile,
    PasswordRequired,
    redeemSubmission,
    ViewLink,
  } from "./submission.ts";
  import type { Grant } from "./share/redeem.ts";
  import { uploadWithProgress } from "./upload.ts";
  /** The most one file may hold, as the server takes it. */
  const LIMIT = 100 * 1048576;
  /** How often one file waits for a busy link before the guest is asked. */
  const RETRIES = 5;
  let {
    secret,
    onview,
  }: {
    secret: string;
    /** The link turned out to be one to look at, not to send to. */
    onview?: (grant: Grant, password: string | undefined) => void;
  } = $props();
  /** Minutes until a link that had too many tries takes another, when the server said. */
  let wait = $state<number>();
  let ready: ReturnType<typeof setInterval> | undefined;
  let submit = $state<Awaited<ReturnType<typeof redeemSubmission>>>();
  let phase = $state<
    | "checking"
    | "password"
    | "ready"
    | "sending"
    | "sent"
    | "closed"
    | "reopen"
    | "failed"
    | "busy"
    | "full"
  >("checking");
  let password = $state("");
  let input = $state<HTMLInputElement>();
  /** Chosen and not yet delivered; a retry sends the same `File` objects. */
  let queue = $state.raw<readonly File[]>([]);
  /** Files that will not be sent, each with what to do about it. */
  let refused = $state.raw<readonly string[]>([]);
  let sent = $state(0);
  /** Of this send: bytes chosen, delivered, and of the file on the way. */
  let total = $state(0);
  let delivered = $state(0);
  let loaded = $state(0);
  let waiting = $state(false);
  let gone = false;
  let resume: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => {
    gone = true;
    clearTimeout(resume);
    clearInterval(ready);
  });
  /** The pressed button is gone: focus lands on what took its place. */
  const land = (node: HTMLElement) => {
    node.focus();
  };
  const pause = (seconds: number) =>
    new Promise<void>((done) => {
      resume = setTimeout(done, seconds * 1000);
    });
  let message = $state("");

  const titles = {
    checking: "Opening your link",
    password: "Password needed",
    ready: "Add files",
    sending: "Add files",
    sent: "Add files",
    full: "Add files",
    closed: "This link does not work",
    reopen: "Open your link again",
    failed: "Could not open the link",
    busy: "Please wait",
  } as const;
  const count = (files: number) =>
    files === 1 ? "1 file" : `${String(files)} files`;

  /** Keeps the minutes left until another try up to date. */
  function countDown(seconds: number | undefined) {
    clearInterval(ready);
    wait = undefined;
    if (!seconds) return;
    const until = Date.now() + seconds * 1000;
    const tick = () => {
      wait = Math.max(0, Math.ceil((until - Date.now()) / 60_000));
      if (wait === 0) clearInterval(ready);
    };
    ready = setInterval(tick, 1000);
    tick();
  }

  async function open() {
    // The secret leaves the address bar at once, so a reloaded page has none.
    if (!secret) {
      phase = "reopen";
      return;
    }
    phase = "checking";
    message = "";
    try {
      submit = await redeemSubmission(
        secret,
        fetch,
        password || undefined,
        uploadWithProgress,
      );
      phase = "ready";
    } catch (error) {
      if (error instanceof PasswordRequired) {
        message = password ? "That password is not right. Try again." : "";
        phase = "password";
      } else if (error instanceof ViewLink && onview)
        onview(error.grant, password || undefined);
      else if (error instanceof ClosedRequest) phase = "closed";
      else if (error instanceof BusyRequest) {
        countDown(error.retryAfter);
        phase = "busy";
      } else phase = "failed";
    }
  }
  onMount(() => {
    void open();
  });

  function choose(files: Iterable<File>) {
    const chosen = [...files];
    if (chosen.length === 0) return;
    queue = chosen.filter((file) => file.size <= LIMIT);
    refused = chosen
      .filter((file) => file.size > LIMIT)
      .map(
        (file) =>
          `${file.name} is larger than 100 MB. Choose a smaller copy of it.`,
      );
    message = "";
  }

  async function send() {
    if (!submit || phase !== "ready") return;
    phase = "sending";
    message = "";
    total = queue.reduce((bytes, file) => bytes + file.size, 0);
    delivered = 0;
    let waits = 0;
    let file: File | undefined;
    while ((file = queue[0])) {
      loaded = 0;
      try {
        await submit(file, (bytes) => (loaded = bytes));
        sent += 1;
        delivered += file.size;
        waits = 0;
      } catch (error) {
        if (error instanceof BusyRequest && waits < RETRIES) {
          waits += 1;
          waiting = true;
          await pause(Math.min(error.retryAfter ?? 10, 60));
          waiting = false;
          if (gone) return;
          continue;
        }
        if (error instanceof ClosedRequest) phase = "closed";
        else if (error instanceof FullRequest) phase = "full";
        else if (error instanceof RejectedFile)
          refused = [
            ...refused,
            `${file.name} was not accepted. Rename it or choose another file.`,
          ];
        else {
          message =
            error instanceof BusyRequest
              ? "It is busy right now. Wait a minute, then press Send again."
              : "The connection was lost. Check it, then press Send again.";
          phase = "ready";
        }
        if (!(error instanceof RejectedFile)) return;
        total -= file.size;
      }
      if (gone) return;
      queue = queue.slice(1);
    }
    phase = sent > 0 ? "sent" : "ready";
  }

  function addMore() {
    queue = [];
    refused = [];
    sent = 0;
    phase = "ready";
  }
</script>

<svelte:window
  onbeforeunload={(event: BeforeUnloadEvent) => {
    if (phase === "sending") event.preventDefault();
  }}
/>

<main>
  <section aria-labelledby="heading">
    <header>
      <span class="mark"><Mark /></span>
      <h1 id="heading">{titles[phase]}</h1>
      {#if phase === "ready" || phase === "sending"}
        <p>You can add photos and files here.</p>
      {/if}
    </header>
    {#if phase === "closed"}
      <p role="status">
        Open it again from the message you got. If it still does not work, ask
        the person who sent it for a new one.
      </p>
    {:else if phase === "reopen"}
      <p role="status">
        To keep your link private, this page does not remember it. Open it again
        from the message you got.
      </p>
    {:else if phase === "full"}
      <p role="status" tabindex="-1" use:land>
        There is no space left for this upload. Tell the person who sent you the
        link.
      </p>
      {#if sent > 0}<p>{count(sent)} arrived before that.</p>{/if}
    {:else if phase === "checking"}
      <p role="status">Checking the link…</p>
    {:else if phase === "failed"}
      <p role="alert">Check your connection, then try again.</p>
      <Button variant="primary" onclick={() => void open()}>Try again</Button>
    {:else if phase === "busy"}
      <p role="alert">
        Too many tries.
        {#if wait === undefined}
          Wait a few minutes, then try again.
        {:else if wait > 0}
          Try again in {wait === 1 ? "a minute" : `${String(wait)} minutes`}.
        {:else}
          You can try again now.
        {/if}
      </p>
      <Button
        variant="primary"
        disabled={(wait ?? 0) > 0}
        onclick={() => void open()}
      >
        Try again
      </Button>
    {:else if phase === "password"}
      <p>
        This link has a password. The person who sent it can tell you what it
        is.
      </p>
      <form
        onsubmit={(event) => {
          event.preventDefault();
          void open();
        }}
      >
        <TextField
          type="password"
          label="Password for this link"
          bind:value={password}
        />
        <Button variant="primary" type="submit">Continue</Button>
      </form>
    {:else if phase === "sent"}
      <p role="status" tabindex="-1" use:land>
        Done, thank you. {count(sent)} arrived.
      </p>
      <Button variant="primary" onclick={addMore}>Add more</Button>
    {:else if phase === "sending"}
      <div class="progress" tabindex="-1" use:land>
        <p role="status">
          Sending {sent + 1} of {sent + queue.length}…
          {#if waiting}Continuing in a moment…{/if}
        </p>
        <ProgressBar
          label="Sending files"
          value={total ? (delivered + loaded) / total : 0}
        />
      </div>
    {:else}
      <input
        bind:this={input}
        type="file"
        multiple
        hidden
        onchange={(event) => {
          choose(event.currentTarget.files ?? []);
          event.currentTarget.value = "";
        }}
      />
      {#if queue.length > 0}
        <ul class="chosen">
          {#each queue as file, index (index)}<li>{file.name}</li>{/each}
        </ul>
        <Button variant="primary" onclick={() => void send()}>
          Send {count(queue.length)}
        </Button>
      {/if}
      <Button
        variant={queue.length > 0 ? "secondary" : "primary"}
        onclick={() => input?.click()}
      >
        {queue.length > 0 ? "Choose others" : "Choose photos or files"}
      </Button>
      <p class="note">
        Each file can be up to 100 MB. Only people with access to the
        destination folder can see what you send.
      </p>
    {/if}
    {#if refused.length > 0 && phase !== "closed"}
      <div role="alert">
        <ul>
          {#each refused as words, index (index)}<li>{words}</li>{/each}
        </ul>
      </div>
    {/if}
    {#if message && phase === "password"}<p role="alert">{message}</p>
    {:else if message}<p role="alert" tabindex="-1" use:land>{message}</p>{/if}
  </section>
</main>

<style>
  main {
    display: grid;
    grid-template-columns: minmax(0, 28rem);
    place-content: center;
    min-block-size: 100dvh;
    padding: var(--space-4);
    box-sizing: border-box;
  }
  section {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-4);
    background: var(--surface);
    border: 1px solid var(--line);
    padding: var(--space-6) var(--space-4);
    border-radius: var(--radius-lg);
    overflow-wrap: anywhere;
    text-align: center;
  }
  [tabindex]:focus-visible {
    border-radius: var(--radius-sm);
    outline: none;
    box-shadow: var(--focus-ring);
  }
  header,
  .progress,
  form {
    display: grid;
    gap: var(--space-2);
  }
  form {
    text-align: start;
  }
  .mark {
    justify-self: center;
  }
  h1,
  p,
  ul {
    margin: 0;
  }
  h1 {
    font: var(--type-title);
  }
  ul {
    padding: 0;
    list-style: none;
  }
  .note {
    color: var(--ink-muted);
  }
  /* A finger's size, and tall enough for large text. */
  section :global(.button) {
    block-size: auto;
    min-block-size: var(--touch-target);
    padding-block: var(--space-2);
  }
</style>

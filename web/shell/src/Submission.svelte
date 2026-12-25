<script lang="ts">
  import { Button, TextField } from "@stube/ui";
  import { onMount } from "svelte";
  import {
    BusyRequest,
    ClosedRequest,
    FullRequest,
    RejectedFile,
    PasswordRequired,
    redeemSubmission,
  } from "./submission.ts";
  let { secret }: { secret: string } = $props();
  let submit = $state<Awaited<ReturnType<typeof redeemSubmission>>>();
  let phase = $state<
    | "checking"
    | "password"
    | "ready"
    | "sending"
    | "sent"
    | "closed"
    | "failed"
    | "full"
  >("checking");
  let password = $state("");
  let file = $state<File>();
  let message = $state("");
  async function open() {
    phase = "checking";
    try {
      submit = await redeemSubmission(secret, fetch, password || undefined);
      phase = "ready";
    } catch (error) {
      if (error instanceof PasswordRequired) {
        message = password ? "Check your password and try again." : "";
        phase = "password";
      } else phase = error instanceof ClosedRequest ? "closed" : "failed";
    }
  }
  onMount(() => {
    void open();
  });
  async function upload() {
    if (!file || !submit || phase !== "ready") return;
    phase = "sending";
    message = "";
    try {
      await submit(file);
      file = undefined;
      phase = "sent";
    } catch (error) {
      if (error instanceof ClosedRequest) phase = "closed";
      else if (error instanceof FullRequest) phase = "full";
      else {
        if (error instanceof RejectedFile) {
          file = undefined;
          message =
            "File rejected. Check its name and size, then choose a file again.";
        } else if (error instanceof BusyRequest)
          message = "Too many files at once. Wait a minute and try again.";
        else message = "Could not confirm delivery. Try sending again.";
        phase = "ready";
      }
    }
  }
</script>

<main>
  <section aria-labelledby="heading">
    <h1 id="heading">Send a file</h1>
    {#if phase === "closed"}
      <p role="status">
        This request is unavailable. Ask the sender for a new link.
      </p>
    {:else if phase === "full"}
      <p role="status">
        This request can't take any more files. Ask the person who sent it for a
        new link.
      </p>
    {:else if phase === "checking"}
      <p role="status">Checking the link…</p>
    {:else if phase === "failed"}
      <p role="alert">Could not open this request. Try again later.</p>
      <Button onclick={() => void open()}>Try again</Button>
    {:else if phase === "password"}
      <form
        onsubmit={(event) => {
          event.preventDefault();
          void open();
        }}
      >
        <TextField
          type="password"
          label="Request password"
          bind:value={password}
        />
        <Button type="submit">Continue</Button>
      </form>
    {:else if phase === "sent"}
      <p role="status">File received.</p>
      <Button
        onclick={() => {
          phase = "ready";
        }}
      >
        Send another file
      </Button>
    {:else}
      <p>
        Only people with access to the destination folder can see submissions.
      </p>
      <label>
        Choose one file up to 1 MiB
        <input
          type="file"
          disabled={phase === "sending"}
          onchange={(event) => {
            file = event.currentTarget.files?.[0];
            message =
              file && file.size > 1048576 ? "Choose a smaller file." : "";
          }}
        />
      </label>
      <Button
        variant="primary"
        loading={phase === "sending"}
        disabled={!file || file.size > 1048576}
        onclick={() => void upload()}
      >
        Send file
      </Button>
    {/if}
    {#if message}<p role="alert">{message}</p>{/if}
  </section>
</main>

<style>
  main {
    display: grid;
    place-items: center;
    min-block-size: 100dvh;
    padding: var(--space-4);
    box-sizing: border-box;
  }
  section {
    display: grid;
    gap: var(--space-4);
    max-inline-size: 32rem;
    min-inline-size: 0;
    background: var(--surface);
    padding: var(--space-6);
    border-radius: var(--radius-lg);
  }
  h1,
  p {
    margin: 0;
  }
  h1 {
    font: var(--type-title);
  }
  form,
  label {
    display: grid;
    gap: var(--space-2);
    min-inline-size: 0;
  }
  input {
    max-inline-size: 100%;
    font: inherit;
  }
</style>

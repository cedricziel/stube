<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { onMount, untrack } from "svelte";
  import Button from "./Button.svelte";
  import Dialog from "./Dialog.svelte";
  import type { SharedCollection } from "./share-questions.ts";
  import SharePanel from "./SharePanel.svelte";
  import { uiTexts } from "./texts/index.ts";

  let {
    ctx,
    object,
    collection,
    description,
    count,
    done,
    onchange,
  }: {
    ctx: ModuleContext;
    /** The global ID of a collection that this person added. */
    object: string;
    collection: Pick<SharedCollection, "name" | "kind" | "one" | "many">;
    /** What the roles allow, where the shared words do not fit the language. */
    description?: string;
    /** How many are in it now. Others may have added some since the page was loaded. */
    count: () => Promise<number | undefined>;
    done: () => void;
    /** Someone gained or lost it. That can be after this dialog was closed. */
    onchange: () => void;
  } = $props();
  // The page may forget it while the dialog closes.
  const [id, about] = untrack(() => [object, { ...collection }] as const);
  const texts = uiTexts();
  let counted = $state<number>();
  /** The panel asks something, and its buttons are the ones that count. */
  let asking = $state(false);
  const locale = $derived(ctx.session.locale);
  const formats = {
    date: (iso: string) =>
      new Intl.DateTimeFormat(locale, { dateStyle: "medium" }).format(
        new Date(iso),
      ),
  };
  onMount(async () => {
    try {
      counted = await count();
    } catch {
      // The question says "all" then.
    }
  });
</script>

{#snippet buttons()}
  <Button variant="primary" onclick={done}>{texts.share.done}</Button>
{/snippet}

<Dialog
  bind:open={
    () => true,
    (open) => {
      if (!open) done();
    }
  }
  title={texts.share.title(about.name)}
  description={description ?? texts.share.about(about.kind, about.many)}
  {...asking ? {} : { actions: buttons }}
>
  <SharePanel
    {ctx}
    object={id}
    {formats}
    roles={{ viewer: texts.share.see, editor: texts.share.change }}
    links={false}
    everyone
    changeRoles
    heading={false}
    collection={{ ...about, count: counted, locale }}
    {onchange}
    onasking={(open: boolean) => (asking = open)}
  />
</Dialog>

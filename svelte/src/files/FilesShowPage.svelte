<!-- One file, at /files/:id, in the current community, switched to the
     file's first one of the person's when it is not in it: who created
     it and its communities among the person's; its bytes shown as the server says its type is shown,
     an image in place, a text or PDF file in a frame, anything else by
     its name and size; with Download, Edit and Delete, which takes it
     out of the person's communities. A click on an image copies it to
     the clipboard, where the device can. Members react to it, and an
     admin of its communities makes it a reaction there. -->
<script>
  import { t } from "ttag";
  import { dateTimeFormat } from "../lib/formats.js";
  import AnimationsToggle from "../lib/AnimationsToggle.svelte";
  import FileImage from "../lib/FileImage.svelte";
  import {
    filesContentUrl,
    filesCopy,
    filesCopySupported,
    filesDelete,
    filesDownload,
    filesDownloadSupported,
    filesGet,
    filesReactionsCreate,
    filesReactionsDelete,
    filesReactionsList,
  } from "../lib/core/index.js";
  import { loaded } from "../lib/loaded.svelte.js";
  import { errorMessageOf } from "../lib/error_message.js";
  import { navigateToUrl, pathParams } from "../lib/router.js";
  import { conflictsIndexUrl, filesEditUrl, filesIndexUrl } from "../lib/routes.js";
  import { fileSize } from "../lib/file_size.js";
  import { currentServerHasSingleCommunity } from "../lib/current_server.svelte.js";
  import { Alert, Button, ErrorMessage, Heading, Link, Page, Text } from "../lib/components/index.js";
  import FilesReactionsSwitches from "./components/FilesReactionsSwitches.svelte";
  import ReactionsButton from "../lib/reactions/ReactionsButton.svelte";
  import { reactionsGiven } from "../lib/reactions/reactions.js";
  import { currentCommunity, currentCommunityUpdateToOneOf } from "../lib/current_community.svelte.js";
  import { filesAsReactionsOffered, filesAsReactionsShown } from "./files_as_reactions.js";

  const id = pathParams().id;
  /** @type {{name: string} | null} */
  let switchedTo = $state(null);
  const file = loaded(async () => {
    const got = await filesGet(id);
    switchedTo = (await currentCommunityUpdateToOneOf(got.communities)) ?? switchedTo;
    return got;
  }, { reloadOnSync: true });
  const can = loaded(async () => ({ download: await filesDownloadSupported(), copy: await filesCopySupported() }));
  let shown = $derived(file.value);
  /** The current community, where the page shows the file and a reaction is given. */
  let reactedIn = $derived(shown?.communities.find((community) => community.id === currentCommunity.value?.id));
  /** The community whose reactions the page shows, the one a reaction is given in. */
  let reactedInId = $derived(reactedIn?.id);
  const reactions = loaded(async () =>
    reactedInId ? filesAsReactionsShown(await filesReactionsList(id, reactedInId)) : undefined, { reloadOnSync: true });
  $effect(() => {
    if (reactedInId) reactions.reload();
  });
  let copied = $state(false);
  let saved = $state("");
  let error = $state("");

  async function copy() {
    error = "";
    try {
      await filesCopy(id);
      copied = true;
      setTimeout(() => (copied = false), 2000);
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }

  async function download() {
    error = "";
    try {
      const path = await filesDownload(id);
      saved = path ? t`Saved to ${path}` : "";
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }

  /** @param {() => Promise<unknown>} change */
  async function changeReactions(change) {
    try {
      await change();
      error = "";
      await reactions.reload();
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }

  async function remove() {
    if (!confirm(t`Delete this file from your communities? A community you are not in keeps it.`)) return;
    try {
      await filesDelete(id);
      await navigateToUrl(filesIndexUrl());
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }
</script>

<Page>
  <Heading level={1}>{shown ? shown.file.name : t`File`}</Heading>

  {#if switchedTo}
    {@const name = switchedTo.name}
    <Alert role="status">{t`Switched to ${name}, where this file is.`}</Alert>
  {/if}
  <ErrorMessage message={error || file.error || reactions.error} />
  {#if shown}
    {@const communityNames = shown.communities.map((community) => community.name).join(", ")}
    <Text tone="muted">
      {shown.creator ? shown.creator.name : t`A former member`}
      {#if !currentServerHasSingleCommunity()}· {t`in ${communityNames}`}{/if}
    </Text>
    <Text tone="muted">
      {shown.file.content_type} · {fileSize(shown.file.size)} · {dateTimeFormat(shown.file.inserted_at)}
      {#if shown.state === "waiting"}
        · {t`waiting to upload`}
      {:else if shown.state === "refused"}
        · {t`not saved on the server`}
      {/if}
    </Text>
    {#if shown.error}
      <Text tone="error" size="sm">{shown.error}</Text>
    {/if}
    {#if shown.state === "refused"}
      <Text><Link href={conflictsIndexUrl()}>{t`Try again or let it go`}</Link></Text>
    {/if}

    {#if shown.shown_as === "image"}
      <AnimationsToggle />
      {#if can.value?.copy}
        <button type="button" class="cursor-copy self-start text-left" title={t`Copy to the clipboard`} onclick={copy}>
          <FileImage src={filesContentUrl(id)} alt={shown.file.name} class="file-shown" />
        </button>
        <Text tone="muted">{copied ? t`Copied` : t`Click the image to copy it`}</Text>
      {:else}
        <div>
          <FileImage src={filesContentUrl(id)} alt={shown.file.name} class="file-shown" />
        </div>
      {/if}
    {:else if shown.shown_as === "text"}
      <iframe src={filesContentUrl(id)} title={shown.file.name} class="file-shown" sandbox=""></iframe>
    {:else if shown.shown_as === "pdf"}
      <iframe src={filesContentUrl(id)} title={shown.file.name} class="file-shown"></iframe>
    {:else}
      <Text tone="muted">{t`This kind of file is not shown here.`}</Text>
    {/if}

    <div class="flex flex-wrap items-center gap-2">
      <ReactionsButton
        counts={reactions.value?.counts}
        rows={reactions.value?.rows}
        {...filesAsReactionsOffered(reactedIn)}
        disabled={!reactedIn}
        onpick={(visual) => reactedIn && changeReactions(() => filesReactionsCreate(id, reactedIn.id, reactionsGiven(visual)))}
        ontakeback={(reactionId) => changeReactions(() => filesReactionsDelete(id, reactionId))}
      />
      {#if can.value?.download}
        <Button size="sm" onclick={download}>{t`Download`}</Button>
      {/if}
      <Button size="sm" href={filesEditUrl(id)}>{t`Edit`}</Button>
      <Button size="sm" variant="ghost" onclick={remove}>{t`Delete`}</Button>
      {#if saved}
        <Text as="span" tone="muted">{saved}</Text>
      {/if}
    </div>
    {#key shown.communities.map((community) => community.id).join()}
      <FilesReactionsSwitches fileId={id} communityIds={shown.communities.map((community) => community.id)} />
    {/key}
  {/if}

  <Link href={filesIndexUrl()}>{t`Back to files`}</Link>
</Page>

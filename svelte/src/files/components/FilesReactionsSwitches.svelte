<!-- Whether members react with the file, in each of its communities the
     person is an admin of: the community's `reactions_file_ids`, see
     docs/design/reactions.md. Changing it needs a connection in the app. -->
<script>
  import { t } from "ttag";
  import { communitiesGet, communitiesSettingsUpdate } from "../../lib/core/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { loaded } from "../../lib/loaded.svelte.js";
  import { permits } from "../../lib/permitted_ids.js";
  import { writableNow } from "../../lib/sync_modes.svelte.js";
  import { Checkbox, ErrorMessage, Heading } from "../../lib/components/index.js";

  /** @type {{fileId: string, communityIds: string[]}} */
  let { fileId, communityIds } = $props();
  const administered = loaded(async () => {
    const answers = await Promise.all(communityIds.map((communityId) => communitiesGet(communityId)));
    return answers
      .filter(({ row, permitted_ids }) => permits(permitted_ids, "update", row.community.id))
      .map(({ row }) => row.community);
  }, { reloadOnSync: true });
  let error = $state("");

  /**
   * @param {{id: string, settings: Record<string, any>}} community
   * @param {boolean} given
   */
  async function change(community, given) {
    error = "";
    const fileIds = /** @type {string[]} */ (community.settings.reactions_file_ids ?? []);
    try {
      await communitiesSettingsUpdate(community.id, {
        ...community.settings,
        reactions_file_ids: given ? [...fileIds, fileId] : fileIds.filter((kept) => kept !== fileId),
      });
      await administered.reload();
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }
</script>

{#if administered.value?.length}
  <section class="flex flex-col gap-2">
    <Heading>{t`Reactions`}</Heading>
    <ErrorMessage message={error || administered.error} />
    {#each administered.value as community (community.id)}
      {@const name = community.name}
      <Checkbox
        toggle
        checked={(community.settings.reactions_file_ids ?? []).includes(fileId)}
        disabled={!writableNow("app_communities", community)}
        onchange={(/** @type {Event & {currentTarget: HTMLInputElement}} */ event) => change(community, event.currentTarget.checked)}
      >
        {t`Members of ${name} react with it`}
      </Checkbox>
    {/each}
  </section>
{/if}

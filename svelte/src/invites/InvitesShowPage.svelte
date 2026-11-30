<!-- An invite, at /invites/:code, the link its email carries: who
     invited the person to which community, to join it. Someone with no
     account on the server, a local or trial user, is asked to get one
     first. See docs/design/communities-visibility-and-joining.md. -->
<script>
  import { t } from "ttag";
  import { invitesAcceptByCode, invitesGetByCode } from "../lib/core/index.js";
  import AccountsNeeded from "../lib/AccountsNeeded.svelte";
  import { currentCommunity, currentCommunityLoad } from "../lib/current_community.svelte.js";
  import { currentUser } from "../lib/current_user.svelte.js";
  import { errorMessageOf } from "../lib/error_message.js";
  import { loaded } from "../lib/loaded.svelte.js";
  import { navigateToUrl, pathParams } from "../lib/router.js";
  import { communitiesIndexUrl, communitiesShowUrl } from "../lib/routes.js";
  import { Button, ErrorMessage, Heading, Link, Page, Text } from "../lib/components/index.js";

  const code = pathParams().code;
  const hasAccount = currentUser.value?.kind === "full";
  const shown = loaded(() => (hasAccount ? invitesGetByCode(code) : Promise.resolve(null)));
  let error = $state("");
  let busy = $state(false);

  async function accept() {
    busy = true;
    error = "";
    try {
      const membership = await invitesAcceptByCode(code);
      currentCommunityLoad().catch(() => (currentCommunity.value = null));
      await navigateToUrl(communitiesShowUrl(membership.community_id));
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }
</script>

<Page>
  <Heading level={1}>{shown.value?.community.name ?? t`Invite`}</Heading>

  {#if currentUser.value && currentUser.value.kind !== "full"}
    <AccountsNeeded kind={currentUser.value.kind} />
  {/if}

  <ErrorMessage message={error || shown.error} />
  {#if shown.value}
    {@const inviter = shown.value.created_by.name}
    {@const community = shown.value.community.name}
    <Text>{t`${inviter} invited you to join ${community}.`}</Text>
    <div class="flex flex-wrap gap-2">
      <Button variant="primary" onclick={accept} disabled={busy}>{t`Join`}</Button>
    </div>
  {/if}
  <Link href={communitiesIndexUrl()}>{t`Back to communities`}</Link>
</Page>

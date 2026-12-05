<!-- What the account menu shows (AccountMenu) and the settings page does
     too, so the two stay the same: who the person is, with a guest's
     notice, and the links to their profile, their account's settings and
     the device's accounts, and Log out. A local user and a guest have no
     log-out, having nothing to log back in with, and no account
     settings. `onclose` runs after a link is followed. -->
<script>
  import { t } from "ttag";
  import AccountsGuestNotice from "../AccountsGuestNotice.svelte";
  import { accountsSignOut, hasDeviceAccounts } from "../core/index.js";
  import { errorMessageOf } from "../error_message.js";
  import { currentUser, currentUserForget } from "../current_user.svelte.js";
  import { navigateToUrl } from "../router.js";
  import { accountsIndexUrl, accountsCurrentShowUrl, accountsSignInUrl, profileEditUrl } from "../routes.js";
  import { ErrorMessage, Icon } from "../components/index.js";

  /** @type {{ onclose?: () => void }} */
  let { onclose } = $props();

  let isGuest = $derived(currentUser.value?.kind === "trial");
  let busy = $state(false);
  let error = $state("");

  async function signOut() {
    error = "";
    busy = true;
    try {
      await accountsSignOut();
      currentUserForget();
      await navigateToUrl(hasDeviceAccounts ? accountsIndexUrl() : accountsSignInUrl());
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }
</script>

{#if currentUser.value}
  <div class="flex flex-col px-3 pt-2 pb-1">
    {#if isGuest}
      <span class="mb-1 font-semibold">{t`Guest`}</span>
      {#if currentUser.value.trial_expires_at}
        <AccountsGuestNotice trialExpiresAt={currentUser.value.trial_expires_at} onsignup={onclose} />
      {/if}
    {:else}
      <span class="truncate font-semibold">{currentUser.value.name}</span>
      <span class="muted truncate">{currentUser.value.kind === "local" ? t`On this device only` : currentUser.value.email}</span>
    {/if}
  </div>
  <ul class="menu w-full p-0">
    <li>
      <a href={profileEditUrl()} onclick={onclose}><Icon name="hero-user-circle" />{t`Profile`}</a>
    </li>
    {#if currentUser.value.kind === "full"}
      <li>
        <a href={accountsCurrentShowUrl()} onclick={onclose}><Icon name="hero-cog-6-tooth" />{t`Account settings`}</a>
      </li>
    {/if}
    {#if hasDeviceAccounts}
      <li>
        <a href={accountsIndexUrl()} onclick={onclose}><Icon name="hero-users" />{t`Switch account`}</a>
      </li>
    {/if}
    {#if currentUser.value.kind === "full"}
      <li>
        <button type="button" onclick={signOut} disabled={busy}>
          <Icon name="hero-arrow-right-start-on-rectangle" />{t`Log out`}
        </button>
      </li>
    {/if}
  </ul>
  <ErrorMessage message={error} />
{/if}

<!-- The person in the app's header. Logged in, their avatar, or their
     initials, opens a menu: who they are, by their email, "On this device
     only" for a local user, or "Guest" for a trial user, whose name is a
     made-up one, with what that means and Sign up, AccountsGuestNotice,
     which a dot on the avatar points to; links to their profile and their
     account's settings; Switch account in the app, to the device's
     accounts; and Log out, all AccountMenuContent, which the settings page
     shows too. In the app a double tap on the avatar switches to the next
     signed-in account at once, on the page last visited in it, and says
     so in a flash message. A visitor sees Start on the web, and Log in in
     the app, to the device's accounts. -->
<script>
  import { t } from "ttag";
  import AccountMenuContent from "./AccountMenuContent.svelte";
  import HeaderMenu from "./HeaderMenu.svelte";
  import { deviceAccountsSwitchNext, hasDeviceAccounts } from "../core/index.js";
  import { errorMessageOf } from "../error_message.js";
  import { flashMessageShow } from "../flash_messages.svelte.js";
  import { currentUser, currentUserForget } from "../current_user.svelte.js";
  import { navigateToUrl } from "../router.js";
  import { pageAfterSignInUrl } from "../pages.js";
  import { accountsIndexUrl, accountsSignInUrl } from "../routes.js";
  import { Avatar, Button } from "../components/index.js";


  let isGuest = $derived(currentUser.value?.kind === "trial");
  let busy = $state(false);

  async function switchToNextAccount() {
    if (busy) return;
    busy = true;
    try {
      const switched = await deviceAccountsSwitchNext();
      if (switched) {
        currentUserForget();
        await navigateToUrl(switched.last_visited_page ?? pageAfterSignInUrl());
        const name = switched.user.name;
        flashMessageShow(t`Switched to ${name}`, { tone: "success" });
      }
    } catch (problem) {
      const reason = errorMessageOf(problem);
      flashMessageShow(t`Could not switch accounts: ${reason}`, { tone: "error" });
    } finally {
      busy = false;
    }
  }
</script>

{#if currentUser.value}
  <HeaderMenu label={isGuest ? t`Account, as a guest` : t`Account`} buttonClass="btn-circle"
    ondoubletap={hasDeviceAccounts ? switchToNextAccount : undefined}
  >
    {#snippet button()}
      <span class="relative inline-flex">
        <Avatar user={currentUser.value} />
        {#if isGuest}
          <span class="bg-warning ring-base-100 absolute -top-0.5 -right-0.5 size-2.5 rounded-full ring-2" data-guest-dot></span>
        {/if}
      </span>
    {/snippet}
    {#snippet children(close)}
      <AccountMenuContent onclose={close} />
    {/snippet}
  </HeaderMenu>
{:else if hasDeviceAccounts}
  <Button variant="primary" size="sm" href={accountsIndexUrl()}>{t`Log in`}</Button>
{:else}
  <Button variant="primary" href={accountsSignInUrl()}>{t`Start`}</Button>
{/if}

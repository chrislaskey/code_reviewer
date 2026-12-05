<!-- The settings, at /settings, which anyone sees: the app's version, the
     links to the public website, and the theme. Someone signed in sees
     the account menu's content below them, AccountMenuContent. -->
<script>
  import { t } from "ttag";
  import { publicPagesOpen, versionGet } from "../lib/core/index.js";
  import { loaded } from "../lib/loaded.svelte.js";
  import { currentUser } from "../lib/current_user.svelte.js";
  import { translationsShown } from "../lib/translations.js";
  import AccountMenuContent from "../lib/layouts/AccountMenuContent.svelte";
  import ThemeChoices from "../lib/layouts/ThemeChoices.svelte";
  import { ErrorMessage, Heading, Link, Page, Text } from "../lib/components/index.js";

  const version = loaded(versionGet);
  const locale = translationsShown();
  const prefix = locale === "en" ? "" : `/${locale}`;

  /** @param {MouseEvent} event @param {"home" | "terms"} page */
  function open(event, page) {
    event.preventDefault();
    publicPagesOpen(page, locale);
  }
</script>

<Page>
  <Heading level={1}>{t`Settings`}</Heading>
  <ErrorMessage message={version.error} />
  {#if version.value}
    <Text>{t`Version ${version.value}`}</Text>
  {/if}
  <ul class="flex flex-col gap-2">
    <li><Link href={prefix || "/"} onclick={(event) => open(event, "home")}>{t`Website`}</Link></li>
    <li><Link href={`${prefix}/terms`} onclick={(event) => open(event, "terms")}>{t`Terms of Service`}</Link></li>
  </ul>
  <Heading level={2}>{t`Theme`}</Heading>
  <ul class="menu w-full max-w-xs p-0">
    <ThemeChoices />
  </ul>
  {#if currentUser.value}
    <Heading level={2}>{t`Account`}</Heading>
    <div class="w-full max-w-xs"><AccountMenuContent /></div>
  {/if}
</Page>

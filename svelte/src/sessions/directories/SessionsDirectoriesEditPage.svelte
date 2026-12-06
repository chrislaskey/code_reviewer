<!-- The directories a new session's repository is picked from, at
     /sessions/directories/edit, kept on the server as the sessions are,
     and where its worktrees are found too: SessionsDirectoriesForm. With
     none listed, the new session page asks for a path, which is added to
     them. -->
<script>
  import { t } from "ttag";
  import { settingsIndexUrl } from "../../lib/routes.js";
  import SessionsDirectoriesForm from "../../lib/SessionsDirectoriesForm.svelte";
  import { Heading, Link, Page, Text } from "../../lib/components/index.js";
</script>

<Page>
  <Heading level={1}>{t`Repository directories`}</Heading>
  <Text tone="muted">
    {t`The new session page lists the repositories in these directories to pick from. Add a repository, or a folder of repositories such as ~/code. A custom path a session is made in is added here too.`}
  </Text>
  <Text tone="muted">
    {t`Sessions in a directory you remove can no longer be merged or closed from the sessions list until it's added again.`}
  </Text>
  <SessionsDirectoriesForm />
  <Link href={settingsIndexUrl()}>{t`Back to Settings`}</Link>
</Page>

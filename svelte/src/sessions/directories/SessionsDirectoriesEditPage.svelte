<!-- The directories a new session's repository is picked from, at
     /sessions/directories/edit: a row per directory, each a repository or a
     folder of them looked into one level deep. They are kept on the server,
     as the sessions are, and are where its worktrees are found too. With
     none listed, the new session page asks for a path, and ~/code is
     watched. Each saved row says how many repositories it holds. -->
<script>
  import { msgid, ngettext, t } from "ttag";
  import { sessionsDirectoriesGet, sessionsDirectoriesUpdate } from "../../lib/core/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { loaded } from "../../lib/loaded.svelte.js";
  import { settingsIndexUrl } from "../../lib/routes.js";
  import { Button, ErrorMessage, Heading, Icon, Input, Link, Page, Text } from "../../lib/components/index.js";

  /** @typedef {{path: string, exists: boolean, repository_count: number}} ListedDirectory */
  /** @typedef {{directories: ListedDirectory[], repositories: {path: string, label: string}[]}} DirectoriesWithRepositories */

  /** @type {{key: number, path: string}[]} */
  let rows = $state([]);
  /** @type {DirectoriesWithRepositories | undefined} */
  let saved = $state();
  let nextKey = 0;
  let busy = $state(false);
  let error = $state("");
  let savedMessage = $state("");

  const directories = loaded(async () => {
    show(await sessionsDirectoriesGet());
  });

  /** @param {DirectoriesWithRepositories} found */
  function show(found) {
    saved = found;
    rows = found.directories.map((directory) => ({ key: nextKey++, path: directory.path }));
    if (rows.length === 0) addRow();
  }

  function addRow() {
    rows.push({ key: nextKey++, path: "" });
  }

  /** @param {number} key */
  function removeRow(key) {
    rows = rows.filter((row) => row.key !== key);
  }

  /** @param {string} path */
  function savedDirectory(path) {
    return saved?.directories.find((directory) => directory.path === path.trim());
  }

  /** @param {ListedDirectory} directory */
  function describe(directory) {
    if (!directory.exists) return t`Not found`;
    const count = directory.repository_count;
    if (count === 0) return t`No repositories`;
    return ngettext(msgid`${count} repository`, `${count} repositories`, count);
  }

  /** @param {SubmitEvent} event */
  async function save(event) {
    event.preventDefault();
    busy = true;
    error = "";
    savedMessage = "";
    try {
      show(await sessionsDirectoriesUpdate({ directories: rows.map((row) => row.path) }));
      savedMessage = t`Saved.`;
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }
</script>

<Page>
  <Heading level={1}>{t`Repository directories`}</Heading>
  <Text tone="muted">
    {t`The new session page lists the repositories in these directories to pick from. Add a repository, or a folder of repositories such as ~/code. With none listed, the page asks for a path.`}
  </Text>
  <ErrorMessage message={directories.error} />
  {#if !directories.loading && !directories.error}
    <form class="flex flex-col gap-3" onsubmit={save}>
      <ul class="flex flex-col gap-2">
        {#each rows as row (row.key)}
          {@const found = savedDirectory(row.path)}
          <li class="flex flex-col gap-1">
            <div class="flex items-center gap-2">
              <!-- untranslated: a path -->
              <Input
                bind:value={row.path}
                spellcheck="false"
                autocapitalize="off"
                autocorrect="off"
                placeholder="~/code"
                aria-label={t`Directory`}
              />
              <Button variant="ghost" size="sm" onclick={() => removeRow(row.key)} aria-label={t`Remove`} title={t`Remove`}>
                <Icon name="hero-trash" />
              </Button>
            </div>
            {#if found}
              <Text size="sm" tone={found.exists && found.repository_count > 0 ? "muted" : "warning"}>{describe(found)}</Text>
            {/if}
          </li>
        {/each}
      </ul>
      <div class="flex flex-wrap items-center gap-2">
        <Button onclick={addRow}><Icon name="hero-plus" /> {t`Add directory`}</Button>
        <Button variant="primary" type="submit" disabled={busy}>{busy ? t`Saving…` : t`Save`}</Button>
        {#if savedMessage}
          <Text as="span" tone="muted">{savedMessage}</Text>
        {/if}
      </div>
      <ErrorMessage message={error} />
    </form>
  {/if}
  <Link href={settingsIndexUrl()}>{t`Back to Settings`}</Link>
</Page>

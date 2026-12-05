<!-- The app's home page, at /home: its features, and in a browser, which
     only signs in, that they are in the apps. Signed out, only Start, to
     log in. -->
<script>
  import { isTauri } from "@tauri-apps/api/core";
  import { t } from "ttag";
  import { hasDeviceAccounts } from "../lib/core/index.js";
  import { currentUser, currentUserLoad } from "../lib/current_user.svelte.js";
  import { loaded } from "../lib/loaded.svelte.js";
  import { Alert, Button, ErrorMessage, Page } from "../lib/components/index.js";
  import Header from "../lib/arc/components/Header.svelte";
  import StillWaves from "../lib/arc/components/StillWaves.svelte";
  import TopBackgroundPattern from "../lib/arc/components/TopBackgroundPattern.svelte";
  import {
    accountsIndexUrl,
    accountsSignInUrl,
    reviewsNewUrl,
    sessionsIndexUrl,
    tracesNewUrl,
  } from "../lib/routes.js";

  const userLoad = loaded(() => currentUserLoad());
</script>

<StillWaves rippleOnLoad />

<TopBackgroundPattern />

<Page wide class="with-waves">
  <Header>
    <!-- untranslated: the app's name -->
    Arc
    {#snippet subtitle()}
      {t`Run Claude Code, Cursor or Codex agent sessions in tmux, review what a change did, and trace a test through it.`}
    {/snippet}
  </Header>

  <ErrorMessage message={userLoad.error} />
  {#if userLoad.loading || userLoad.error}
    <!-- nothing until it is known who is signed in -->
  {:else if !currentUser.value}
    <div>
      <Button variant="primary" href={hasDeviceAccounts ? accountsIndexUrl() : accountsSignInUrl()}>{t`Start`}</Button>
    </div>
  {:else}
    {#if !isTauri()}
      <Alert class="mb-6">
        {t`Sessions, reviews and traces run in Arc's apps for the Mac and the iPhone. In a browser you can only manage your account.`}
      </Alert>
    {/if}

    <section>
      <a class="raised-panel feature" href={sessionsIndexUrl()}>
        <h2 class="section-heading">{t`Sessions`}</h2>
        <p>{t`The agent sessions started here`}</p>
        <p class="muted">
          {t`See whether the agent is busy or idle in each tmux session this app started, open one in your terminal app, or start a new one.`}
        </p>
      </a>
    </section>

    <section>
      <a class="raised-panel feature" href={reviewsNewUrl()}>
        <h2 class="section-heading">{t`Reviews`}</h2>
        <p>{t`Review the changes of a repository`}</p>
        <p class="muted">
          {t`Pick a git repository with Elixir or Rust code and what to compare: uncommitted changes, one commit, or one branch against another.`}
        </p>
      </a>
    </section>

    <section>
      <a class="raised-panel feature" href={tracesNewUrl()}>
        <h2 class="section-heading">{t`Traces`}</h2>
        <p>{t`Trace a test through the changes`}</p>
        <p class="muted">
          {t`Pick a test and read every call below it, top to bottom like a stack trace, with each function marked against the base of the comparison.`}
        </p>
      </a>
    </section>
  {/if}
</Page>

<style>
  .feature {
    display: block;
    padding: 1rem 1.25rem;
    color: inherit;
    text-decoration: none;
  }

  .feature h2 {
    margin-bottom: 0.35rem;
  }
</style>

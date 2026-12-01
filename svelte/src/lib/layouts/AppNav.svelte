<!-- The app's navigation: a gutter down the window's left edge with a tab
     per part of the app, the open one joined to the page like a file
     folder's tab, and the theme menu as a tile at the bottom, below the
     app's header (AppHeader). On the desktop its empty parts drag the
     window. On small windows the gutter is hidden and BottomBar
     takes its place. A visitor sees Home only; staff on the web see Ops,
     another entry, which the router leaves to the browser (`target`).
     The open tab is the one whose path the page's starts with. An app
     whose required setting is false (APP_PAGES_REQUIRED_SETTINGS) has
     no tab, nor has Communities on a server with a single community. Feed
     opens the current community's feed, else the person's own, with how
     many of its items they have not seen; it is the open tab on either
     feed. -->
<script>
  import { t } from "ttag";
  import BottomBar from "./BottomBar.svelte";
  import Badge from "../components/Badge.svelte";
  import Icon from "../components/Icon.svelte";
  import ThemeMenu from "./ThemeMenu.svelte";
  import { folderTabPath } from "./folder_tab.js";
  import { currentPathname } from "../router.js";
  import {
    communitiesFeedShowUrl,
    communitiesIndexUrl,
    filesIndexUrl,
    forumIndexUrl,
    homeUrl,
    opsHomeUrl,
    postsIndexUrl,
    supportIndexUrl,
    usersCurrentFeedShowUrl,
  } from "../routes.js";
  import { onSynced } from "../core/index.js";
  import { currentCommunity } from "../current_community.svelte.js";
  import { feedsUnseen, feedsUnseenLabel, feedsUnseenLoad } from "../feeds/feeds_unseen.svelte.js";
  import { currentUser } from "../current_user.svelte.js";
  import { currentServer, currentServerHasSingleCommunity, currentServerLoad } from "../current_server.svelte.js";
  import { APP_PAGES_REQUIRED_SETTINGS } from "../pages.js";

  /** @typedef {{ id: string, label: string, icon: string, href: string, target?: string, count?: string, opens?: (pathname: string) => boolean }} Link */


  currentServerLoad().catch(() => {});

  // Asked again when the person changes, or their community, which
  // feedsUnseenLoad reads before it waits
  $effect(() => {
    if (currentUser.value) feedsUnseenLoad();
  });
  $effect(() =>
    onSynced(() => {
      if (currentUser.value) feedsUnseenLoad();
    }),
  );

  /** @param {string} pathname */
  function isFeedPath(pathname) {
    return pathname === usersCurrentFeedShowUrl() || (pathname.startsWith(`${communitiesIndexUrl()}/`) && pathname.endsWith("/feed"));
  }

  /** The Feed tab: the current community's feed, else the person's own. */
  let feedLink = $derived(
    currentCommunity.value
      ? {
          href: communitiesFeedShowUrl(currentCommunity.value.id),
          count: feedsUnseenLabel(feedsUnseen.value.community),
        }
      : { href: usersCurrentFeedShowUrl(), count: feedsUnseenLabel(feedsUnseen.value.personal) },
  );

  /** @param {Link} link */
  function linkEnabled({ id, href }) {
    if (id === "communities") return !currentServerHasSingleCommunity();
    const setting = APP_PAGES_REQUIRED_SETTINGS[href];
    const settings = /** @type {Record<string, unknown> | undefined} */ (currentServer.value?.settings);
    return !setting || (settings?.[setting] ?? true);
  }

  /** @type {Link[]} */
  let everyLink = $derived([
    { id: "home", label: t`Home`, icon: "hero-home", href: homeUrl() },
    ...(currentUser.value
      ? [
          { id: "feeds", label: t`Feed`, icon: "hero-newspaper", ...feedLink, opens: isFeedPath },
          { id: "posts", label: t`Posts`, icon: "hero-document-text", href: postsIndexUrl() },
          { id: "files", label: t`Files`, icon: "hero-folder", href: filesIndexUrl() },
          { id: "communities", label: t`Communities`, icon: "hero-user-group", href: communitiesIndexUrl() },
          { id: "support", label: t`Support`, icon: "hero-lifebuoy", href: supportIndexUrl() },
          { id: "forum", label: t`Forum`, icon: "hero-chat-bubble-left-right", href: forumIndexUrl() },
        ]
      : []),
    ...(currentUser.value?.permissions?.includes("ops:app:get")
      ? [{ id: "ops", label: t`Ops`, icon: "hero-wrench-screwdriver", href: opsHomeUrl(), target: "_self" }]
      : []),
  ]);

  let links = $derived(everyLink.filter(linkEnabled));

  let current = $derived(
    links.find(({ href, opens }) =>
      opens ? opens(currentPathname()) : currentPathname() === href || currentPathname().startsWith(`${href}/`),
    )?.id ?? "",
  );

  /* The shape spills this far under the page, so the two never show a seam;
     it is clipped there, so it never covers the page. */
  const OVERLAP = 2;
  const CORNER_RADIUS = 10;
  const FEET_RADIUS = 10;

  let width = $state(0);
  let height = $state(0);
  /** @type {Record<string, HTMLElement>} */
  let tiles = $state({});

  // Measured again whenever the gutter is, or the open tab changes.
  let shape = $derived.by(() => {
    if (height === 0) return "";
    const tile = tiles[current];
    const tab = tile ? { left: tile.offsetLeft, top: tile.offsetTop, bottom: tile.offsetTop + tile.offsetHeight } : null;
    return folderTabPath({
      width: width + OVERLAP,
      height,
      edge: width,
      tab,
      cornerRadius: CORNER_RADIUS,
      feetRadius: FEET_RADIUS,
    });
  });
</script>

<nav class="app-gutter" aria-label={t`Main`} bind:clientWidth={width} bind:clientHeight={height}>
  <svg class="tab-shape" width={width + OVERLAP} {height} style="clip-path: inset(0 {OVERLAP}px 0 0)" aria-hidden="true">
    <path d={shape} />
  </svg>
  <div class="gutter-top"></div>
  {#each links as link (link.id)}
    <a href={link.href} target={link.target} class="tile" class:current={current === link.id} bind:this={tiles[link.id]}>
      <Icon name={link.icon} class="tile-icon" />
      {link.label}
      {#if link.count}
        <Badge tone="primary">{link.count}</Badge>
      {/if}
    </a>
  {/each}
  <div class="spacer" data-tauri-drag-region></div>
  <ThemeMenu />
</nav>

<BottomBar {links} {current} />

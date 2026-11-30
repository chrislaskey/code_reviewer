<!-- The ops app's frame: its nav above each page. -->
<script>
  import { homeUrl } from "../../lib/routes.js";
  import { Link } from "../../lib/components/index.js";
  import { opsHomeUrl, opsNotificationsIndexUrl, opsSuspensionsIndexUrl } from "../routes.js";

  /** @type {{ children: import("svelte").Snippet }} */
  let { children } = $props();
</script>

<main class="page">
  <nav class="flex flex-wrap items-center gap-4">
    <Link href={opsHomeUrl()}><span class="font-semibold">Ops</span></Link>
    <Link href={opsSuspensionsIndexUrl()}>Suspensions</Link>
    <Link href={opsNotificationsIndexUrl()}>Notifications</Link>
    <span class="grow"></span>
    <Link href={homeUrl()}>Back to the app</Link>
  </nav>
  {@render children()}
</main>

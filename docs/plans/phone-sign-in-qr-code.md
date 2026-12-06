# Plan: a phone signs in to the desktop's server with a QR code

Arc's DMG app runs its own web server while it is open, see
`docs/plans/desktop-runs-web-server.md`. A phone reaches it on the
tailnet, at `https://<mac>.<tailnet>.ts.net:4821`, through `tailscale
serve` (`tauri/src/web_server/tailscale.rs`). Today the phone app's
default server is the one compiled into its build, `bin/dev`'s port for a
dev build. No build can know someone else's Mac name or tailnet, so
another person types the address under **Custom server** in Accounts.

This plan shows the address as a QR code on the desktop. The phone's
camera opens Arc with the address filled in. It also fixes the setup
guide's Next after Back, found while testing.

## 1. What the person sees

- **Desktop, Settings:** a "Sign in from your phone" section. It shows
  the QR code, the address as text with a Copy button, and one line
  telling the person to scan it with the phone's camera. When the
  address is unknown, it shows why instead: Tailscale is not installed,
  Tailscale is not up, or `tailscale serve` did not start.
- **Desktop, setup guide:** a skippable step, `phone_sign_in`, after
  `repository_directories`. It shows the same QR code and text, and the
  reason when there is none.
- **Phone:** the camera reads the code and offers to open Arc. Arc opens
  Accounts with the Custom server dialog filled in with the address and
  already checked, as if typed. The person confirms, then signs in
  through the server's sign-in page, as for any custom server today.

## 2. Decisions, agreed 2026-12-05

1. **What the code holds: a link in the app's own URL scheme**, such as
   `com.chrislaskey.arc://servers/new?url=https%3A%2F%2Fmac.tail1234.ts.net%3A4821`.
   - The phone's camera opens the app straight from it.
   - The scheme is the bundle identifier, so it can't collide with
     another app's. A plain `arc://` might: the Arc browser uses it.
   - Universal links (`https://` links that open the app) are not
     possible here. The app's entitlements must list each domain at
     build time, and every person's tailnet domain is different.
   - Rejected: the plain `https://` address in the code. The camera
     would open it in Safari, not in the app.
2. **New crates, agreed as AGENTS.md asks:**
   - `tauri-plugin-deep-link` (Tauri's official plugin) registers the
     scheme and hands the link to the app.
   - `qrcode` (Rust) makes the QR code as SVG, in Rust as AGENTS.md
     prefers, so the page only shows it.
3. **The step has nothing to check** (`Check::Unchecked`): Next marks it
   done. A real check, such as "a phone has signed in to this server",
   could come later. It goes in `docs/suggestions/setup-guide.md`.
4. **Scanning inside the app** (`tauri-plugin-barcode-scanner`) is left
   for later. The phone's own camera covers it without a camera
   permission. Noted in `docs/suggestions/accounts.md`.

## 3. Desktop: the address and its QR code

- **The tailnet address.** After serve starts, `TailscaleServe::start`
  also runs `tailscale status --json` and reads `Self.DNSName`. It drops
  the trailing dot and keeps `https://<DNSName>:<port>`. When there is no
  address, it keeps why: not installed, not up, or serve failed.
  `DesktopWebServer` (`tauri/src/web_server.rs`) holds that result, the
  address or the reason. Serve starts after the window is up, so the
  page reloads to pick up the address once it is there.
- **The command:** `web_server_phone_sign_in_get` in
  `tauri/src/web_server_phone_sign_in.rs`, compiled in every build so a
  build with no server answers `{ reason: "no_server" }`
  (`web_server.rs` is compiled only with the `server` feature). It
  answers `{ url, link, qr_code_svg }` or `{ reason }`. `link` is the
  scheme URL from section 2. The QR code is made from `link`.
- **The QR code:** a function in the same file, with `qrcode` an
  optional dependency of the `server` feature, unit-tested. Not in
  `core/src/helpers/`: `helpers.rs` is a framework file, and only Arc
  uses it (changed while building, 2026-12-05).
- **Web:** none. The browser has no tailnet of its own to show, and
  `svelte/src/lib/core/http-api.js` answers `no_server`, so the page
  hides the section.

## 4. Desktop: the pages

- **Settings** (`svelte/src/settings/SettingsIndexPage.svelte`, a seam):
  the section shows only where the command applies, the desktop that
  runs a server.
- **The step:**
  - `core/src/app/setup_guide/phone_sign_in_step.rs`, listed in
    `core/src/app/setup_guide.rs`.
  - It is present only when the device's fact `phone_sign_in` is
    applicable, which `tauri/src/app/setup_guide_facts.rs` reports on a
    desktop with a server. That is the same pattern as
    `repository_directories`.
  - It is skippable, Scope `Device`.
  - Its page is `svelte/src/setup/steps/PhoneSignInStep.svelte`, listed
    in `steps/index.js`.
- **A shared component:** `svelte/src/lib/PhoneSignInQrCode.svelte`,
  used by both; in `lib/`, as AGENTS.md asks of a component shared
  across folders. It shows the code, the address, the Copy button and the
  reason.
- Every word goes through ttag. The Spanish `.po` is updated as for any
  page.

## 5. Phone: opening the link

- Register the scheme with `tauri-plugin-deep-link` in
  `tauri/tauri.conf.json` (`plugins.deep-link.mobile`, the scheme from the
  identifier) and in `tauri/src/lib.rs`. This also covers a link that
  opens the app from closed.
- The app checks the link (`servers/new`, an `https` `url`) in Rust and
  emits it to the pages. Anything else is logged and ignored.
- The pages go to `/accounts?server_url=<url>`.
  `AccountsCustomServer.svelte` opens filled in and runs the check it
  runs today. The build's `multiServer` setting still decides, and Arc's
  is `any`.
- The desktop app may get the same scheme. Opening the link there does
  the same, which is harmless.

## 6. Fix: Next after Back in the setup guide

**What happens.** On a step already done or skipped, Next goes to the
next *pending* step, not the next step
(`svelte/src/setup/SetupShowPage.svelte`: `following.find(pending)`). So
after Back:

- with no pending step after the current one, the button reads Finish
  and closes the guide (the case hit);
- with a done step and then a pending one, Next jumps over the done one.

The skip over done steps is meant for the guide opening at a pending
step. Back and Next should then move one step at a time.

**Fix.** Next goes to the step right after the current one, as it
already does when the guide is opened from Settings. Opening the guide
still lands on the first pending step (`SetupIndexPage.svelte`), so a
fresh run still starts where work is left.

**Where.** `SetupShowPage.svelte` is a framework file. The fix goes to
the template (`starter_pack`), following AGENTS.md "Sending a change from
an app to the template". It has a changelog entry, and Arc merges it with
`bin/framework update`. Update `docs/design/setup-guide.md` where it
describes Next.

## 7. Order of work

1. The setup guide fix in the template, then merge it into Arc. It is
   small, stands alone and is shipped by itself.
2. The tailnet address and the reason, in `tailscale.rs`, with tests for
   reading `DNSName` from sample `tailscale status --json` output.
3. The QR code helper and `web_server_phone_sign_in_get`.
4. The Settings section and the shared component.
5. The `phone_sign_in` step.
6. The phone side: the deep-link plugin, checking the link, and
   `/accounts?server_url=`.
7. Check by hand: `bin/build desktop` and install it, then
   `bin/reinstall` the phone. Scan from Settings and from the step with
   the camera, sign in, and see the account on the Mac's server. Also
   open the app from closed through the link, and check the reasons with
   Tailscale off.

Each step runs the checks of AGENTS.md section 2.

## 8. Not in this plan

- Changing the phone build's compiled-in default server.
- Scanning inside the app (section 2, item 4).
- A check that a phone has signed in (section 2, item 3).
- Sending the deep link for a custom server to the template. It would
  serve any app with `multiServer`, so it is a candidate once it settles
  in Arc. The desktop's server and Tailscale stay Arc's own.

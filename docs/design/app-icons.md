# App icons

An app's icon is one of several options kept in the repository, so a
choice can be changed back.

- **An option** is a folder in `tauri/icons/options/`: `icon.svg` and a
  1024x1024 `icon.png` made from it. The picture fills the whole square,
  with no rounded corners; iOS rounds it, and the App Store rejects an
  icon with transparency.
- **macOS does not round an icon.** It shows `icon.icns` as drawn, so a
  full square looks larger than the icons around it. `bin/icons` makes
  the macOS icon from the option: the picture at 824x824 on a 1024x1024
  transparent square, corners rounded (radius 185), with a soft shadow
  below, as Apple's icon template has it. `icon.icns` and `icon.png` are
  made from that; iOS and Windows use the full square. An option still
  has no rounded corners or shadow of its own.
- **`tauri/icons/options/default`** names the option in use.
- **`bin/icons use NAME`** makes an option the icon: it runs
  `cargo tauri icon` (twice: the square, and the rounded macOS picture
  made with `magick`) and writes the desktop icons into `tauri/icons/` and
  the iOS icons, without an alpha channel, into
  `tauri/gen/apple/Assets.xcassets/AppIcon.appiconset/`. `bin/icons` lists
  the options. Android has no project here, so its icons are not written.
- **Web icons** are written into `svelte/src/static/` (Vite's `publicDir`,
  served at `/`): `favicon.svg` (the option's `icon.svg`), `favicon.ico`,
  `apple-touch-icon.png` (180x180), and `icon-192.png` and `icon-512.png`
  for `site.webmanifest`. They are the plain square, since browsers round
  it themselves, and the PNGs have no alpha channel, as iOS fills it with
  black. The `<!-- icon-links -->` marker in each HTML entry becomes the
  links in `svelte/src/lib/icon_links.html`, see `vite.config.js`; the
  quick picker is a desktop window and has none. `site.webmanifest` holds
  the app's name, edited once by hand; there is no service worker, so the
  app is not usable offline as a web app.
- **`bin/icons check`** confirms each file `use` writes is there, the web
  PNGs have their sizes and `favicon.svg` is the option in use. `bin/lint
  icons` runs it, and it is in `bin/lint`'s default targets.
- **Framework and app.** `bin/icons` is framework. Everything it reads and
  writes is an example in `framework.toml`: the template ships paper plane
  options, and an app deletes them, adds its own folders and runs
  `bin/icons use`. No seam is needed, since the app edits no framework
  file.

A merge of a template update that changes the icon files brings in the
template's icon until the app runs `bin/icons use` again.

The template's options are a paper plane in four colours: `paper-plane-sky`
(the default), `paper-plane-green-gold`, `paper-plane-navy-gold` and
`paper-plane-violet`.

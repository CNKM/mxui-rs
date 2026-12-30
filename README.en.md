# MXUI·RS

[简体中文](README.md) | English

A GUI shell for MAME: one `mxui-rs.exe` file. Open it to browse, search and filter tens of thousands of MAME machines, view artwork and info, verify ROMs, edit `mame.ini`, and launch games in one click.

> **Notes**
> - MXUI·RS is only a GUI shell for MAME. It does not include MAME, and it ships no game ROMs, BIOS files or artwork.
> - It is aimed at people who already have MAME working (`mame.exe` can start a game); this GUI just plugs into it.
> - Bring your own ROMs — they are easy to find; handle them yourself.

![Home: random pick + machine list](docs/screenshots/en/01-home.png)

## Features

- **Machine library**: after you pick the MAME folder on first start, it scans `mame.exe -listxml` and builds the database (50,000+ machines); later starts open instantly.
- **First-run guide**: auto-detects the MAME folder, or asks you to choose one — the folder picker marks folders that contain `mame.exe`, and a wrong folder is reported right away. Every build stage (reading the machine list / writing the database / DAT files / indexing ROM zips / verifying ROMs) shows numeric progress, and on failure shows the reason with Retry or Open settings.
- **Browse & search**: list and cover-grid views (virtual scrolling); search covers Chinese names, English names, ROM names, manufacturers and pinyin initials (`三国战纪` → `sgzj`).
- **Filter folders**: sidebar groups for Library (All / Favorites / Playable / Missing ROM), Machine Type, Driver Status, Features, Original / Clone, Manufacturer, Year, Players, Display, Resolution, Refresh rate, Channels, Controller, CPU, plus custom `folders/*.ini`; groups start collapsed, click the arrow to expand.
- **Details & artwork**: the right panel shows artwork (cover / title / screenshot / cabinet / flyer / control panel…), overview, info (history / mameinfo / command / gameinit / story…) and ROM verification results with machine specs; artwork opens in a large view, where Copy image puts it on the clipboard.
- **Random pick**: the top card picks a random machine (from the search results while searching); tune its Rating with 👍 / 👎 (-10 to 10) — higher scores are picked more often; click the card to open its details.
- **Launch games**: one-click launch with `-rompath` added automatically; advanced launch supports save / snapshot / playback / output dirs, software name and extra arguments; the game window is brought to front.
- **mame.ini editor**: 318 options with Chinese descriptions, grouped as Common / Display / Audio / Input / Paths / System / All, searchable, with automatic backup before saving.
- **ROM verification**: verifies zips under rompath using merge / cloneof / romof rules, counting playable, complete, missing ROM, bad ROM and CHD; the window cannot be closed while verifying; results refresh the list.
- **Favorites**: a star on each game row and grid card — click to favorite, click again to remove (without changing the selection or launching); favorites are a filter folder.
- **IPS patches**: the ✦ button on the details panel opens the patch dialog — it shows the game ROM file and the patch folder (click a path to copy it), lists existing patches, lets you import and apply a local .ips file, or revert to the original in one click; `ips/<machine>/*.ips` and `ips/<machine>.dat` are packed into a patch package automatically and applied on next launch (or launch right away with Launch now).
- **Auto-update**: checks GitHub for a new version in the background after start, shows a prompt, then downloads (multi-threaded chunks) → replaces → restarts; a badge after the version in Settings → About does the same.
- **Interface language**: Settings → General → Language offers 中文 / English, applied right after saving (both the UI and backend messages switch). The language files are `data\lang\zh.json` and `en.json` (Chinese source text → translation) and can be edited directly; missing keys fall back to the built-in defaults.
- **Game names list**: Settings → General → Game names list picks a name table in any language (e.g. `mame_cn.lst`); the file is copied into the MAME folder and `system_names` is written to `ui.ini` (MAME shows those names on launch). Clearing it restores MAME's built-in names. Changing the list re-imports only the names (with a progress dialog), not the DATs.
- **Interface**: dark aurora theme (Aurora / Ember / Matrix); a native window without system borders (the top bar is the title bar, with custom minimize / maximize / close buttons on the right) and a 1px theme gradient outline; single instance — launching again brings the existing window to the front.

## Interface

| Cover grid | Details panel |
| --- | --- |
| ![Cover grid](docs/screenshots/en/02-grid.png) | ![Details panel](docs/screenshots/en/03-detail.png) |

| Settings | MAME options | Verify ROMs |
| --- | --- | --- |
| ![Settings](docs/screenshots/en/04-settings.png) | ![MAME options](docs/screenshots/en/05-mame-ini.png) | ![Verify ROMs](docs/screenshots/en/06-audit.png) |

## Running

```powershell
# Just run it (first start asks for the MAME folder, then scans and builds the library)
mxui-rs.exe

# Specify the MAME folder / port / force a rebuild
mxui-rs.exe --mame "G:\Game\Emue\Mame" --port 17890
mxui-rs.exe --rebuild
mxui-rs.exe --no-open         # start the local server only, no window
```

- Data folder: `<folder of the exe>\data\` (`config.json`, `mxui.db`, `lang\`, `WEB\`) — portable; delete `data\` for a full reset; the `MXUI_RS_DIR` environment variable overrides it.
- MAME folder: `--mame` argument → config → the exe folder and its parent → `%MAME_DIR%` → the first PATH entry containing `mame.exe`; if none is found, a dialog asks you.
- The window is 1500×940 centered by default and remembers its position, size and maximized state.
- Requires the Microsoft Edge WebView2 Runtime that ships with Windows (present by default on Windows 11 and recent Windows 10); if missing, the same URL opens in your default browser.

## Technical details

> If you only care about using the app, you can stop here.

### Architecture

```
src/
  main.rs      arguments, single-instance check, HTTP server thread, window shell wiring
  state.rs     AppState, progress (Progress)
  library.rs   -listxml import, DAT import, ROM audit scheduling, background build task
  shell.rs     WebView2 native window (tao + wry, user data in data\WEB), game window to front, single-instance focus
  update.rs    GitHub latest-release check (WinHTTP), multi-threaded Range download, replace exe and restart
  config.rs    config (<exe>\data\config.json) and MAME folder detection
  i18n.rs      interface language: embedded language files, writes data\lang, reads user overrides, /api/lang.js
  pinyin.rs    Chinese → pinyin initials table (for pinyin search)
  mameini.rs   mame.ini parse/save (keeps comments and sections)
  listxml.rs   streaming mame -listxml parser (quick-xml) → Machine struct
  db.rs        SQLite schema, machine import, queries (folders/filters/sort/paging), details, DAT tables, favorites, rating
  dats.rs      mameinfo/command/gameinit/story/sysinfo/history.xml/scores3.htm/mame_cn.lst parsers
  art.rs       image/video zip index and reading
  audit.rs     rompath zip central-directory index + CRC verification (merge/clone/romof/CHD/samples)
  run.rs       MAME argument building, process management, IPS patch application, game window to front
  api.rs       HTTP API (axum) and static assets (web/ embedded via rust-embed), local-only origin check
web/
  index.html   page skeleton
  styles.css   interface styles
  ui_kit.js    custom form controls (dropdown / number / toggle / path)
  ini_meta.js  types and descriptions for the 318 mame.ini options
  ini_tab.js   MAME options tab (category tabs, search, draft save) and folder picker
  boot.js      startup waiting screen and first-run guide (choose MAME folder, failure reason, retry)
  i18n.js      front-end translation (window.T / applyI18n, dictionary from /api/lang.js)
  update_ui.js auto-update UI (startup check, update dialog, About version badge)
  app.js       front-end logic (virtual scroll, folder tree, details, settings, IPS / advanced launch)
lang/
  zh.json / en.json        interface language files (Chinese source → translation), embedded into the exe at build time
assets/
  icon.ico / icon_128.rgba   application icon
build.rs      embeds the exe icon resource (winresource)
docs/
  screenshots/             README screenshots
```

- **Stack**: Rust backend (axum + SQLite with bundled rusqlite) + native WebView2 window (wry + tao); the front end is HTML/CSS/JS embedded into the exe (rust-embed).
- **Window**: system title bar, borders and shadow are removed (WS_POPUP + transparent window); the page top bar is the title bar (drag / double-click to maximize), custom minimize / maximize / close buttons in the top-right control the window over WebView2 IPC, and all four edges can still be dragged to resize; a 1px theme gradient outline around the window (`body.has-ipc::after`, cyan top-left → purple bottom-right) with a 1px dark inner outline and a soft inner shadow; panels sit 4–6px from the window edge with 12px radius (9px for list rows / cards, 7px for small controls). For debugging, set `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` and inspect the page over the DevTools protocol.
- **Local only**: the HTTP server binds `127.0.0.1` only and rejects requests with a non-local Host or a foreign Origin.
- **Performance**: ROM zip indexes are read straight from the central directory and built in parallel with listxml / DAT import; full rebuilds write in batches (WAL/fsync off, 256MB page cache); DATs are written in primary-key order; ROM verification uses zero-copy deserialization; SQLite uses `mmap_size=512MB` with a large page cache; folder counts come from a single scan aggregation with background warm-up; artwork zip indexes are warmed up in the background; the first screen fetches 300 rows and prefetches two screens, paging carries `total` to skip repeated `COUNT(*)`; the atlas index is built on demand (single-threaded warm-up after the build, evicted after 10 minutes idle); list paging queries play count / rating only for the machines on the page; the random pick is a single-pass streaming weighted sample; the front-end row cache keeps only rows near the viewport; the build parses in a stream and writes into a temp table before an atomic swap, ROM verification reads and writes in batches, and the SQLite page cache and mmap limits are tuned per use.
- **Info DATs**: `mameinfo.dat`, `messinfo.dat`, `command.dat`, `gameinit.dat`, `story.dat`, `sysinfo.dat`, `history.xml`, `scores3.htm` are imported automatically; incremental rebuild by file signature. The game names list (`mame_cn.lst` etc., GBK/UTF-8) is imported separately — see Settings → General → Game names list.
- **Artwork/video**: `icons/icons.zip` (`<romset>.ico`), `snap/snap.zip`, `titles/titles.zip`, `snap/<romset>/0000.png` and the `flyer/cabinet/marquee/cpanel/pcb/cover/end/boss/logo/score/versus/gameover/select/artpreview/howto/video` folders; in-memory zip index with on-demand reads.

### Build

```powershell
# needs Rust (stable, msvc) + VS Build Tools (rusqlite bundled needs cl.exe)
cargo build --release
# output: target\release\mxui-rs.exe (the web front end is embedded via rust-embed, single executable)
```

Debug builds use the Windows GUI subsystem too (no console window); in debug builds the front-end files are read from `web\` on disk, so style/script changes need no rebuild.

### Data and write locations

| Location | When it is written |
| --- | --- |
| `<exe>\data\config.json` | on start (first run / config changes), saving settings, favorites / last run machine |
| `<exe>\data\mxui.db` (+ `-wal`/`-shm` temp files) | machine/DAT import, ROM verification results, favorites, play counts, ratings |
| `<exe>\data\lang\zh.json`, `en.json` | default language files written on first start (existing files are kept; edit freely) |
| `<exe>\data\WEB\` | WebView2 user data folder (cache / GPU cache etc., created on first window open) |
| `<mame_dir>\mame.ini` (backup `mame.ini.mxui-rs.bak`) | only when Save settings is clicked in Settings → MAME options |
| `<mame_dir>\ui.ini` (backup `ui.ini.mxui-rs.bak`) | only when the game names list changes in Settings → General; touches only the `system_names` line |
| `<mame_dir>\ipscache\roms\<romset>.zip`, `ipscache\cfg\` | only when IPS patches are applied |

Nothing else is written by the app; MAME itself writes cfg/nvram/snap etc. according to its `mame.ini`.

SQLite tables: `machines` (one row per machine: name / Chinese and English names / year / manufacturer / source / type / driver status / display / ROM stats / verification result / `detail` JSON), `dats(romset, kind, body)` (mameinfo / command / gameinit / story / sysinfo / history / scores), `sw_history(list, name, body)`, `favorites(name, added_at)`, `cn(name, loc)`, `plays(name, count, last_at)`, `rating(name, score)`, `meta(k, v)`.

### HTTP API

| Method | Path | Description |
| --- | --- | --- |
| GET | `/api/lang.js` | current interface dictionary (`window.__LANG = {code, dict}`) |
| GET | `/api/state` | global state: config, build id, machine count, progress, running process, last exit |
| GET | `/api/games?folder=&q=&mt=&rt=&ds=&ct=&me=&st=&chd=&sort=&asc=&offset=&limit=` | paged query (with `total`) |
| GET | `/api/game/{name}` | machine details (ROM/CHD/devices/display/verification) |
| GET | `/api/game/{name}/info` | info text (history/mameinfo/command/…) |
| GET | `/api/game/{name}/art` | available artwork kinds and counts |
| GET | `/api/art/{kind}/{name}[/{idx}]` | image/video bytes |
| GET | `/api/folders` | folder tree (counts, favorites list) |
| POST | `/api/run` `{name, opts}` | launch MAME (increments play count) |
| POST | `/api/stop` | stop the current MAME process |
| POST | `/api/audit` | re-verify ROMs |
| POST | `/api/retry` | retry the background library build after an init failure |
| GET/POST | `/api/ini` | read / batch-save mame.ini options |
| GET | `/api/fs?path=&files=` | folder browsing (folder / file picker; `files` is a comma-separated extension filter such as `lst`) |
| GET/POST | `/api/settings` | read / save config |
| POST | `/api/favorite` `{name, add}` | add / remove favorite |
| POST | `/api/last-folder` `{folder}` | remember the current folder (restored on next start) |
| GET | `/api/random?folder=&q=&mt=&rt=&ds=&ct=&me=&st=&chd=` | random machine (follows the current folder / search / filters, weighted by rating, returns `{name, score}`) |
| POST | `/api/random/rate` `{name, delta}` | rating ±1 (clamped to -10..10) |
| GET | `/api/ips/{name}` / POST `/api/ips/apply` / POST `/api/ips/import?name=&filename=` / POST `/api/ips/clear` | IPS patch list / apply / import and apply (body is the .ips bytes, max 16 MB) / revert to original |
| GET | `/api/update` | update state (current/latest version, notes, asset URL, download progress) |
| POST | `/api/update/check` | check for updates now |
| POST | `/api/update/apply` | start download, replace and restart |
| GET | `/api/open-url?u=` | open an https link (release page) in the default browser |

### Not covered / future

- M1 player (external `m1.exe`) is not integrated; only the field description is kept.
- Software list browsing: `softwarelists`/`slots` are stored, but browsing software entries and launching from them is not implemented yet (advanced launch can type a software name).
- Video preview (`video/` mp4 files) has no Range support yet; the front end does not play it inline.
- 7z ROM verification: only `*.zip` is indexed for now.

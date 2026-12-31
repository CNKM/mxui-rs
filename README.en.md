# MXUI·RS

[简体中文](README.md) | English

A GUI shell for MAME: one `mxui-rs.exe` file. Open it to browse, search and filter tens of thousands of MAME machines, view artwork and info, verify ROMs, edit `mame.ini` visually, and launch games in one click.

> **Notes**
> - MXUI·RS is only a GUI shell for MAME. It does not include MAME, and it ships no game ROMs, BIOS files or artwork.
> - It is aimed at people who already have MAME working (`mame.exe` can start a game); this GUI just plugs into it.
> - Bring your own ROMs.

![Home: sidebar filters, random pick, machine list and details panel](docs/screenshots/en/01-home.png)

## Interface and features

### Browse, search and filter

- **Machine library**: after you pick the MAME folder on first start, it scans `mame.exe -listxml` and builds the database (50,000+ machines); later starts open instantly.
- **Sidebar**: Library (All games / Favorites / ROM OK / ROM incomplete, with colour-coded icons), Machine type, Driver status, Features, Original / Clone, Manufacturer, Year, Players, Display, Resolution, Refresh rate, Channels, Controller, CPU, Driver source, plus custom `folders/*.ini` categories; groups start collapsed, click the arrow to expand.
- **Search**: Chinese names, English names, ROM names, manufacturers and pinyin initials (`sgzj` → 三国战纪); press `/` to focus the search box.
- **Exclude categories**: hover any category row in the sidebar and click ⊘ to exclude it globally (e.g. Device / Clone / Preliminary / Mechanical / a manufacturer…). Excluded categories disappear from every folder, search and random pick; they show as yellow chips above the list that you can remove one by one, and are saved to `config.json` so they stay excluded on the next start. Sidebar counts still show the whole library.
- **Random pick**: the top card picks a random machine from the current folder / search / filters; click Shuffle for another one. The stats on its right show Machines / ROM OK / Favorite / Last run (clickable).
- **List**: virtual scrolling; each row shows a thumbnail, Chinese and English names, ROM name, type, year, manufacturer, resolution and refresh rate, driver source, ROM status, favorite star, play count and players; sortable by name, localized name, ROM name, year, manufacturer, driver status, ROM count, CHD, players, driver source, play count and rating; the ↑/↓ button next to the sort dropdown flips ascending / descending, and both the sort field and direction are remembered for the next start; `↑` `↓` to select, `Enter` to launch.
- **Right-click menu**: right-click a list row, a cover grid card or the details panel to copy the ROM name, copy the full ROM zip path, open the ROM folder in Explorer, or copy the launch command.
- **Favorites**: a star on each game row and grid card — click to favorite, click again to remove (without changing the selection or launching); the Favorites button in the top bar filters to them.

![Cover grid](docs/screenshots/en/02-grid.png)

- **Cover grid**: switch between list and cover grid from the top bar; the grid browses by cover or title image with virtual scrolling, highlights the selected card and syncs the details panel on the right.

### Details, artwork and rating

- **Details panel**: title artwork, Chinese and English names, tags (type / year / manufacturer / ROM status / players / driver status) and action buttons (Play, ⚙ Advanced launch, ★ Favorite, ✦ IPS patches, 👍 / 👎 Rating).
- **Art**: Cover, Title, Screens, Cabinet, Flyer, Marquee, CPanel, PCB, Marks and more; click an image to open the full-screen preview — page through, use thumbnails, close with `Esc`, or use Copy image to put it on the clipboard.
- **Info and ROM**: info covers history / mameinfo / command / gameinit / story / sysinfo and more; the ROM tab shows verification results and file details; the Details tab shows machine specs.
- **Rating**: 👍 +1 / 👎 -1 (-10 to 10); higher scores are picked more often by the random pick, lower scores less often (negative values are allowed); sortable by rating.

![Details and artwork](docs/screenshots/en/03-detail.png)

### Launching games and IPS patches

- **Launch**: Play now / Play starts MAME with `-rompath` added automatically and brings the game window to the front; the status bar shows the running state and offers Stop.
- **Advanced launch (⚙)**: save state, autosave, record / playback input, input / snapshot / NVRAM folders, record MNG / AVI / WAV, software list item and extra arguments; applies to this launch only.
- **IPS patches (✦)**: shows the game ROM file and patch folder (click a path to copy it); import and apply a local `.ips` file (the PATCH header is validated), or restore the original in one click; `ips/<machine>/*.ips` and `ips/<machine>.dat` are packed into a patched ROM automatically, applied on next launch, or use Launch now.

![IPS patches](docs/screenshots/en/04-ips.png)

### Settings, themes and updates

- **Tabs**: General / Paths / MAME options / Appearance / Database / Log / About.
- **General**: interface language (中文 / English, applied right after saving — both the UI and backend messages switch), game names list, default view, hide MAME console window, verify ROMs after start, extra MAME args.
- **Paths**: the MAME folder and a note about the data files; changing the MAME folder rebuilds the machine index and re-verifies ROMs on save.
- **Appearance**: theme (Aurora (default) / Ember / Matrix, applied instantly) and list icon size 24–96 px.
- **Auto-update**: checks GitHub for a new version in the background after start, shows a prompt, then downloads (multi-threaded chunks) → replaces → restarts; the badge after the version in About does the same.
- **Game names list**: pick a name table in any language (e.g. `mame_cn.lst`); it is copied into the MAME folder and `system_names` is written to `ui.ini` (MAME shows those names on launch). Clearing it restores MAME's built-in names. Changing the list re-imports only the names (with a progress dialog), not the DATs.
- **Language files**: `data\lang\zh.json` and `en.json` (Chinese source text → translation) can be edited directly and take effect on the next start; missing keys fall back to the built-in defaults.
- **Window**: dark theme; a native window without system borders (the top bar is the title bar — drag it, double-click to maximize, with custom minimize / maximize / close buttons on the right), resizable from all four edges, with a 1px theme gradient outline; the sidebar can be collapsed: while open, its collapse button sits at the top of the sidebar next to the Category label; once collapsed, the button moves back to the top bar; single instance — launching again brings the existing window to the front; position, size and maximized state are remembered on close.

![Settings](docs/screenshots/en/05-settings.png)

### Database

- **Settings → Database**: shows the `mxui.db` file name (hover for the full path, click to copy the path), total database size (including the WAL) and counters for machines / audited machines / favorites / ratings / play count / DAT entries.
- **Optimize database**: checkpoints the WAL, runs VACUUM to rebuild the database and ANALYZE to refresh query statistics (needs a second click to confirm; disabled while a library build or ROM verification is running). The line below the buttons shows the current free pages / reclaimable space — VACUUM only reclaims free pages left by deleted data, so without free pages the file size stays the same while fragmentation and statistics are still refreshed.
- **Check database**: runs `PRAGMA integrity_check` to verify database pages and indexes (read-only, changes nothing) and reports whether it is intact and how long it took.

### Log

- **Settings → Log**: shows the `mxui.log` file name (hover for the full path, click to copy the path), size and contents (above 512 KB only the last 512 KB is shown, with a note), with Refresh.
- **Clear log**: needs a second click to confirm; it also deletes the rotated `mxui.log.1` and reports the space freed. Start-up, library builds and ROM verification are all written to `data\mxui.log` — check here first when troubleshooting.

![Log](docs/screenshots/en/06-log.png)

### MAME options (visual mame.ini editor)

- 300+ `mame.ini` options with Chinese descriptions, grouped as Common / Display / Audio / Input / Paths / System / All and searchable; switches, numbers, text, dropdowns and paths (with Browse).
- Edits are kept as a draft and written to `mame.ini` only when you click Save settings; `mame.ini.mxui-rs.bak` is backed up before saving.

![MAME options](docs/screenshots/en/07-mame-ini.png)

### Keyboard shortcuts

`/` or `Ctrl+F` focuses the search box, `↑` `↓` selects previous / next, `Enter` launches the selected machine, `R` shuffles the random pick, `F` favorites / unfavorites the selected machine, `G` switches list / cover grid, `1`–`5` switches the details tab (Art / Overview / Info / ROM / Details), `Esc` closes a dialog / image preview or clears the search, `←` `→` browse previous / next in the image preview, and `F1` (or `?`) opens the shortcut help. Single-key shortcuts are ignored while typing in a text field.

### Verify ROMs

- Triggered by ⟳ in the top bar or Verify ROMs after start in Settings; verifies the zips under rompath using merge / cloneof / romof rules and counts playable, ROM OK, Missing ROM, Bad ROM and CHD.
- Progress is shown while verifying and the window cannot be closed; when done, the results are shown and the list refreshes.

![Verify ROMs](docs/screenshots/en/08-audit.png)

## First start

- MAME folder detection: `--mame` argument → config → the exe folder and its parent → `%MAME_DIR%` → the first PATH entry containing `mame.exe`; if none is found, a dialog asks you. The folder picker marks folders that contain `mame.exe`, and a wrong folder is reported right away.
- Once chosen, it scans `mame.exe -listxml` and builds the library; every stage (reading the machine list / writing the database / DAT files / indexing ROM zips / verifying ROMs) shows numeric progress, and on failure shows the reason with Retry or Open settings.

## Running

```powershell
# Just run it (first start asks for the MAME folder, then scans and builds the library)
mxui-rs.exe

# Specify the MAME folder / port / force a rebuild / local server only
mxui-rs.exe --mame "G:\Game\Emue\Mame" --port 17890
mxui-rs.exe --rebuild
mxui-rs.exe --no-open
```

- Data folder: `<folder of the exe>\data\` (`config.json`, `mxui.db`, `lang\`, `WEB\`, plus the generated folder-count cache `folders_cache.json`) — portable; delete `data\` for a full reset; the `MXUI_RS_DIR` environment variable overrides it.
- The window is 1500×940 centered by default and remembers its position, size and maximized state.
- Requires the Microsoft Edge WebView2 Runtime that ships with Windows (present by default on Windows 11 and recent Windows 10); if missing, the same URL opens in your default browser.

## Technical overview

- **Stack**: Rust backend (axum + SQLite with bundled rusqlite) + native WebView2 window (wry + tao); the HTML / CSS / JS front end is embedded into the exe via rust-embed — the release is a single ~3.6 MB executable.
- **Local only**: the HTTP server binds `127.0.0.1` only and rejects non-local Host / foreign Origin requests; besides `<exe>\data\`, it only writes `mame.ini` when saving MAME options, `ui.ini` when changing the game names list, and `ipscache\` when applying IPS patches.
- **Build**: `cargo build --release` → `target\release\mxui-rs.exe` (needs Rust stable + VS Build Tools).
- **Layout**: `src/` backend (library, queries, artwork, verification, launch, updates, window), `web/` front-end ES modules, `lang/` Chinese and English language files, `docs/screenshots/` README screenshots, `assets/` icons.

## Known limitations

- ROM verification only indexes `*.zip`; 7z is not verified yet.
- The M1 player (external `m1.exe`) is not integrated.
- Software list entries cannot be browsed yet; advanced launch lets you type a software name manually.
- Video preview (`video/` mp4 files) is not played inline yet.

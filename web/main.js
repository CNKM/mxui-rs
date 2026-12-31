/* boot: start polling, restore the view, wire the window chrome */
import { apiPost } from './util.js';
import { applyI18n } from './i18n.js';
import { S } from './state.js';
import { bus } from './bus.js';
import { applyTheme } from './ui.js';
import { enhanceControls } from './ui_kit.js';
import { pollState, loadFolders, syncQuickButtons, findFolder, revealActiveFolder, renderFilterChips } from './app.js';
import { reloadList } from './list.js';
import { loadHero } from './hero.js';
import { bootModal } from './boot.js';
import { initWindowChrome } from './modals.js';
import { checkUpdateUi } from './update_ui.js';
import './toolbar.js';
import './detail.js';
import './contextmenu.js';
import './settings.js';

/* ---------------- shell behaviours ---------------- */
// behave like a native app window: no browser right-click menu (inputs keep it for copy/paste)
document.addEventListener('contextmenu', (e) => {
  const t = e.target;
  // the lightbox image keeps the native menu: 「复制图片」 is the fallback when the clipboard button is blocked
  if (t && t.closest && t.closest('input, textarea, [contenteditable="true"], #lightbox-img')) return;
  e.preventDefault();
});
// WebView2 cannot open new windows, so any external http(s) link goes to the system browser
document.addEventListener('click', (e) => {
  const a = e.target && e.target.closest ? e.target.closest('a[href^="http://"], a[href^="https://"]') : null;
  if (!a) return;
  e.preventDefault();
  apiPost('/api/open-url', { u: a.href }).catch(() => {});
});

/* ---------------- boot ---------------- */
(async function boot() {
  // the modules register their cross-module actions on `bus` when they are imported: fail loudly
  // here if a registration was forgotten instead of hitting an undefined call later
  const need = ['pollState', 'loadFolders', 'reloadList', 'doRenderVisible', 'updateResultInfo', 'loadHero', 'renderHeroStats', 'selectMachine', 'runMachine', 'toggleFav', 'syncSelection', 'syncFavStar'];
  const missing = need.filter((k) => typeof bus[k] !== 'function');
  if (missing.length) throw new Error('missing actions: ' + missing.join(', '));
  applyI18n();
  initWindowChrome();
  renderFilterChips();
  enhanceControls(document);
  bootModal();
  await Promise.all([pollState(), loadFolders()]);
  // restore folder from config
  if (S.cfg && S.cfg.last_folder && findFolder(S.cfg.last_folder)) { S.folder = S.cfg.last_folder; }
  syncQuickButtons();
  revealActiveFolder(); // on start the current category is expanded when it is a group (or inside one)
  applyTheme(S.cfg.theme || 'aurora');
  reloadList();
  loadHero();
  setTimeout(checkUpdateUi, 1200);
})();

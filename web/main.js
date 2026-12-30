'use strict';
/* boot: start polling, restore the view, wire the window chrome */
/* ---------------- boot ---------------- */
(async function boot() {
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

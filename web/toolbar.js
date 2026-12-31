/* top bar: search, keyboard shortcuts + help, view switch, sort */
import { $, $$, debounce, esc } from './util.js';
import { S, SORT_DESC } from './state.js';
import { T } from './i18n.js';
import { closeModal, openModal } from './ui.js';
import { closeCSelect } from './ui_kit.js';
import { setFolder, persistSetting, renderFilterChips, toggleRail, syncSortDirBtn } from './app.js';
import { reloadList, syncSelection, doRenderVisible, selectFirstResult, stepSelection, requestJumpFirst } from './list.js';
import { loadHero } from './hero.js';
import { runMachine, closeLightbox, lightboxStep, toggleFav } from './detail.js';

/* ---------------- search ---------------- */
$('#search').addEventListener('input', debounce(onSearchInput, 200));
$('#search').addEventListener('focus', syncSelection);
$('#search').addEventListener('blur', syncSelection);
// the hero pick scans every matching machine on the server: wait for a typing pause before
// asking for a new one (the list itself still follows the 200 ms debounce)
const heroAfterSearch = debounce(loadHero, 450);
function onSearchInput() {
  const v = $('#search').value;
  S.q = v;
  $('.search-wrap').classList.toggle('has-text', !!v);
  renderFilterChips();
  reloadList();
  heroAfterSearch();
}
$('#search-clear').addEventListener('click', () => { $('#search').value = ''; onSearchInput(); $('#search').focus(); });
function focusSearch() { $('#search').focus(); $('#search').select(); }

/* ---------------- keyboard ---------------- */
// Escape: close the open dropdown / lightbox / modal, otherwise clear the search box
document.addEventListener('keydown', (e) => {
  if (e.key !== 'Escape') return;
  if (closeCSelect()) return;
  if (!$('#lightbox').classList.contains('hidden')) { closeLightbox(); return; }
  if ($('#modal-root').lastElementChild) { closeModal(); return; }
  if (document.activeElement === $('#search') && $('#search').value) { $('#search').value = ''; onSearchInput(); }
});

const SHORTCUTS = [
  { k: ['/', 'Ctrl+F'], t: '聚焦搜索框' },
  { k: ['↑', '↓'], t: '选择上一个 / 下一个' },
  { k: ['Enter'], t: '启动选中的机台' },
  { k: ['R'], t: '换一个随机精选' },
  { k: ['F'], t: '收藏 / 取消收藏当前机台' },
  { k: ['G'], t: '切换列表 / 封面网格' },
  { k: ['1', '2', '3', '4', '5'], t: '切换详情页签（图集 / 概览 / 资料 / ROM / 详情）' },
  { k: ['Esc'], t: '关闭弹窗 / 大图预览，或清空搜索' },
  { k: ['←', '→'], t: '在大图预览中翻看上一张 / 下一张' },
  { k: ['F1', '?'], t: '打开快捷键帮助' },
];
function openShortcutsHelp() {
  const row = (r) => `<div class="sc-row"><span class="sc-keys">${r.k.map((k) => `<kbd>${esc(k)}</kbd>`).join('')}</span><span class="sc-desc">${T(r.t)}</span></div>`;
  const html = `
  <div class="modal-head"><h3>${T('快捷键')}</h3><button class="icon-btn sm" data-modal-close>×</button></div>
  <div class="modal-body sc-body">
    ${SHORTCUTS.map(row).join('')}
    <div class="muted sc-note">${T('在输入框中打字时不会触发单键快捷键。')}</div>
  </div>
  <div class="modal-foot"><button class="btn ghost" data-modal-close>${T('关闭')}</button></div>`;
  openModal(html, { cls: 'sc-modal' });
}

document.addEventListener('keydown', (e) => {
  // the lightbox swallows the list shortcuts: ← / → flip through the gallery, everything else is ignored
  if (!$('#lightbox').classList.contains('hidden')) {
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); lightboxStep(e.key === 'ArrowRight' ? 1 : -1); }
    return;
  }
  const tag = (document.activeElement && document.activeElement.tagName) || '';
  const typing = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';
  const modalOpen = !!$('#modal-root').lastElementChild;
  // Ctrl+F also focuses the search box (outside dialogs)
  if ((e.ctrlKey || e.metaKey) && !e.altKey && (e.key === 'f' || e.key === 'F') && !modalOpen) {
    e.preventDefault(); focusSearch(); return;
  }
  if (e.key === '/' && !typing && !modalOpen) {
    e.preventDefault(); focusSearch();
  }
  if (e.key === 'Enter' && S.selected && !typing && !modalOpen) {
    runMachine(S.selected);
  }
  if (e.key === 'ArrowDown' && document.activeElement === $('#search') && !modalOpen) {
    // ArrowDown while typing in the search box jumps to the first game of the list; with no
    // results nothing happens
    if ($('#search').value !== S.q) { onSearchInput(); requestJumpFirst(); }
    else if (S.total == null) requestJumpFirst();
    else if (selectFirstResult()) e.preventDefault();
    return;
  }
  if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && !modalOpen && !typing) {
    e.preventDefault();
    stepSelection(e.key === 'ArrowDown' ? 1 : -1);
    return;
  }
  // single-key shortcuts: ignored while typing, in dialogs, or with modifiers held
  if (typing || modalOpen || e.ctrlKey || e.metaKey || e.altKey) return;
  if (e.key === '?' || e.key === 'F1') { e.preventDefault(); openShortcutsHelp(); return; }
  if (e.key === 'r' || e.key === 'R') { e.preventDefault(); loadHero(); return; }
  if (e.key === 'f' || e.key === 'F') { if (S.selected) { e.preventDefault(); toggleFav(S.selected); } return; }
  if (e.key === 'g' || e.key === 'G') { e.preventDefault(); setView(S.view === 'grid' ? 'list' : 'grid'); return; }
  if (e.key >= '1' && e.key <= '5' && e.key.length === 1) {
    const t = $$('.d-tab', $('#detail-inner'))[Number(e.key) - 1];
    if (t) { e.preventDefault(); t.click(); }
  }
});

/* ---------------- folder shortcuts / view switch / sort ---------------- */
$('#btn-fav').addEventListener('click', () => setFolder(S.folder === 'favorite' ? 'all' : 'favorite'));
function setView(view) {
  if (view !== 'list' && view !== 'grid') return;
  if (S.view === view) return;
  S.view = view;
  $$('#view-seg button').forEach((x) => x.classList.toggle('active', x.dataset.view === view));
  $('#list-wrap').scrollTop = 0;
  doRenderVisible();
  persistSetting({ view: S.view }); // keep the saved view (and the settings page) in sync
}
$$('#view-seg button').forEach((b) => b.addEventListener('click', () => setView(b.dataset.view)));
$('#btn-rail').addEventListener('click', () => toggleRail());
$('#rail-collapse').addEventListener('click', () => toggleRail());
$('#cur-folder').addEventListener('click', () => {
  // the chip only brings the category list back; it never changes the current category
  if ($('#layout').classList.contains('rail-collapsed')) toggleRail();
});
$('#sort').addEventListener('change', (e) => {
  S.sort = e.target.value;
  S.asc = !SORT_DESC.has(S.sort); // a new field starts in its natural direction
  syncSortDirBtn();
  reloadList();
  persistSetting({ sort: S.sort, sort_dir: S.asc ? 'asc' : 'desc' }); // remembered for the next start
});
$('#sort-dir').addEventListener('click', () => {
  S.asc = !S.asc;
  syncSortDirBtn();
  reloadList();
  persistSetting({ sort_dir: S.asc ? 'asc' : 'desc' });
});

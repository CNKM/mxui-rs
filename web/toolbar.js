/* top bar: search, keyboard navigation, view switch, sort */
import { $, $$, debounce } from './util.js';
import { S } from './state.js';
import { closeModal } from './ui.js';
import { closeCSelect } from './ui_kit.js';
import { setFolder, persistSetting, renderFilterChips, toggleRail } from './app.js';
import { reloadList, syncSelection, doRenderVisible, selectFirstResult, stepSelection, requestJumpFirst } from './list.js';
import { loadHero } from './hero.js';
import { runMachine, closeLightbox, lightboxStep } from './detail.js';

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

/* ---------------- keyboard ---------------- */
// Escape: close the open dropdown / lightbox / modal, otherwise clear the search box
document.addEventListener('keydown', (e) => {
  if (e.key !== 'Escape') return;
  if (closeCSelect()) return;
  if (!$('#lightbox').classList.contains('hidden')) { closeLightbox(); return; }
  if ($('#modal-root').lastElementChild) { closeModal(); return; }
  if (document.activeElement === $('#search') && $('#search').value) { $('#search').value = ''; onSearchInput(); }
});
document.addEventListener('keydown', (e) => {
  // the lightbox swallows the list shortcuts: ← / → flip through the gallery, everything else is ignored
  if (!$('#lightbox').classList.contains('hidden')) {
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); lightboxStep(e.key === 'ArrowRight' ? 1 : -1); }
    return;
  }
  const tag = (document.activeElement && document.activeElement.tagName) || '';
  if (e.key === '/' && tag !== 'INPUT' && tag !== 'TEXTAREA' && !$('#modal-root').lastElementChild) {
    e.preventDefault(); $('#search').focus(); $('#search').select();
  }
  if (e.key === 'Enter' && S.selected && tag !== 'INPUT' && tag !== 'TEXTAREA' && !$('#modal-root').lastElementChild) {
    runMachine(S.selected);
  }
  if (e.key === 'ArrowDown' && document.activeElement === $('#search') && !$('#modal-root').lastElementChild) {
    // ArrowDown while typing in the search box jumps to the first game of the list; with no
    // results nothing happens
    if ($('#search').value !== S.q) { onSearchInput(); requestJumpFirst(); }
    else if (S.total == null) requestJumpFirst();
    else if (selectFirstResult()) e.preventDefault();
    return;
  }
  if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && !$('#modal-root').lastElementChild && tag !== 'INPUT' && tag !== 'TEXTAREA') {
    e.preventDefault();
    stepSelection(e.key === 'ArrowDown' ? 1 : -1);
  }
});

/* ---------------- folder shortcuts / view switch / sort ---------------- */
$('#btn-available').addEventListener('click', () => setFolder(S.folder === 'available' ? 'all' : 'available'));
$('#btn-fav').addEventListener('click', () => setFolder(S.folder === 'favorite' ? 'all' : 'favorite'));
$$('#view-seg button').forEach((b) => b.addEventListener('click', () => {
  S.view = b.dataset.view;
  $$('#view-seg button').forEach((x) => x.classList.toggle('active', x === b));
  $('#list-wrap').scrollTop = 0;
  doRenderVisible();
  persistSetting({ view: S.view }); // keep the saved view (and the settings page) in sync
}));
$('#btn-rail').addEventListener('click', () => toggleRail());
$('#cur-folder').addEventListener('click', () => {
  // the chip only brings the category list back; it never changes the current category
  if ($('#layout').classList.contains('rail-collapsed')) toggleRail();
});
// fields where "larger / newer first" is the natural order; everything else sorts A→Z
const SORT_DESC = new Set(['year', 'roms', 'chd', 'players', 'plays', 'rating', 'refresh']);
$('#sort').addEventListener('change', (e) => { S.sort = e.target.value; S.asc = !SORT_DESC.has(S.sort); reloadList(); });

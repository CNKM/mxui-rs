'use strict';
/* top bar: search, keyboard navigation, view switch, sort */
/* ---------------- top bar events ---------------- */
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
document.addEventListener('keydown', (e) => {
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
    if ($('#search').value !== S.q) { onSearchInput(); UI.jumpFirstOnLoad = true; }
    else if (S.total == null) UI.jumpFirstOnLoad = true;
    else if (selectFirstResult()) e.preventDefault();
    return;
  }
  if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && !$('#modal-root').lastElementChild && tag !== 'INPUT' && tag !== 'TEXTAREA') {
    e.preventDefault();
    stepSelection(e.key === 'ArrowDown' ? 1 : -1);
  }
});
// focus the search box; existing text is selected so typing replaces it
function focusSearch() {
  const inp = $('#search');
  if (!inp) return;
  inp.focus();
  if (inp.value) inp.select();
}
// ArrowDown in the search box: select the first row of the list and hand the keyboard over to
// the list (so the following arrows move through the results)
function selectFirstResult() {
  if (!(S.total > 0)) return false;
  $('#list-wrap').scrollTop = 0;
  S.selIdx = 0;
  const inp = $('#search');
  if (inp) inp.blur();
  const r = S.cache.get(0);
  if (r) selectMachine(r.n);
  else fetchChunk(0, UI.listGen).then(() => { const rr = S.cache.get(0); if (rr) selectMachine(rr.n); });
  return true;
}
function stepSelection(delta) {
  if (S.total == null || S.total === 0) return;
  let idx = -1;
  for (const [i, r] of S.cache) if (r.n === S.selected) { idx = i; break; }
  if (idx < 0 && Number.isFinite(S.selIdx) && S.selIdx < S.total) idx = S.selIdx; // selected row may have been evicted from the cache
  if (delta < 0 && idx === 0) { focusSearch(); return; } // ArrowUp on the first row goes back to the search box
  if (idx < 0) idx = 0; else idx = Math.max(0, Math.min(S.total - 1, idx + delta));
  S.selIdx = idx; // keep the fallback position in sync with keyboard moves too
  const r = S.cache.get(idx);
  const wrap = $('#list-wrap');
  const targetTop = S.view === 'list' ? idx * UI.rowH : Math.floor(idx / Math.max(1, gridCols())) * 226;
  if (targetTop < wrap.scrollTop + 40 || targetTop > wrap.scrollTop + wrap.clientHeight - 80) wrap.scrollTop = Math.max(0, targetTop - 80);
  if (r) selectMachine(r.n);
  else { fetchChunk(Math.floor(idx / CHUNK), UI.listGen).then(() => { const rr = S.cache.get(idx); if (rr) selectMachine(rr.n); }); }
}
function gridCols() {
  const w = $('#list-wrap').clientWidth - 8;
  return Math.max(1, Math.floor((w + 12) / (218 + 12)));
}

$('#btn-available').addEventListener('click', () => setFolder(S.folder === 'available' ? 'all' : 'available'));
$('#btn-fav').addEventListener('click', () => setFolder(S.folder === 'favorite' ? 'all' : 'favorite'));
$$('#view-seg button').forEach((b) => b.addEventListener('click', () => {
  S.view = b.dataset.view;
  $$('#view-seg button').forEach((x) => x.classList.toggle('active', x === b));
  $('#list-wrap').scrollTop = 0;
  doRenderVisible();
  persistSetting({ view: S.view }); // keep the saved view (and the settings page) in sync
}));
$('#btn-rail').addEventListener('click', toggleRail);
$('#cur-folder').addEventListener('click', () => {
  // the chip only brings the category list back; it never changes the current category
  if ($('#layout').classList.contains('rail-collapsed')) toggleRail();
});
// fields where "larger / newer first" is the natural order; everything else sorts A→Z
const SORT_DESC = new Set(['year', 'roms', 'chd', 'players', 'plays', 'rating', 'refresh']);
$('#sort').addEventListener('change', (e) => { S.sort = e.target.value; S.asc = !SORT_DESC.has(S.sort); reloadList(); });

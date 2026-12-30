/* games list: paging, virtual scrolling, row / card markup, keyboard selection helpers */
import { $, esc, fmtNum, debounce, api, htmlToEl } from './util.js';
import { T } from './i18n.js';
import { S, UI } from './state.js';
import { toast } from './ui.js';
import { updateStatusInfo } from './status.js';
import { bus } from './bus.js';

const CHUNK = 60;
const FIRST_BATCH = 300; // first list request loads several screens at once so rows are filled right away

// list-owned state (was part of the shared UI object)
const listUi = {
  gen: 0,
  rafPending: false,
  rowMap: new Map(),       // list view: row index -> element
  gridMap: new Map(),      // grid view: block index -> row element
  mode: '',                // 'list' | 'grid'
  colsSig: '',             // grid columns/card-width signature
  renderedTotal: -1,
  selKey: '',              // last selection highlight applied (skips redundant scans while scrolling)
  jumpFirst: false,        // ArrowDown in the search box: select the first result once it arrives
  selIdx: null,            // keyboard cursor (falls back to it when the selected row left the cache)
  cache: new Map(),        // row index -> row payload
  pending: new Set(),      // chunk indexes in flight
  missingIcons: new Set(), // machines whose icon 404'd (skip the request when the row is rebuilt)
};

function listParams(offset, limit) {
  const p = new URLSearchParams();
  p.set('folder', S.folder);
  if (S.q.trim()) p.set('q', S.q.trim());
  p.set('mt', S.filters.mt);
  p.set('rt', S.filters.rt);
  p.set('ds', S.filters.ds);
  p.set('ct', S.filters.ct);
  p.set('me', S.filters.me);
  p.set('st', S.filters.st);
  p.set('chd', S.filters.chd);
  if (S.excluded.length) p.set('ex', JSON.stringify(S.excluded));
  p.set('sort', S.sort);
  p.set('asc', S.asc ? '1' : '0');
  p.set('offset', offset);
  p.set('limit', limit);
  if (offset > 0 && S.total != null) p.set('total', S.total);
  return p.toString();
}

// the row highlight only belongs to the list while the keyboard is not in the search box
function searchFocused() { return document.activeElement === $('#search'); }
// selection-only update: toggle the .sel class in place, never rebuild the visible rows.
// rows are created with the right class, so this scan is only needed when the selection changes.
export function syncSelection() {
  const key = (S.selected || '') + (searchFocused() ? '\u0001q' : '');
  if (listUi.selKey === key) return;
  listUi.selKey = key;
  document.querySelectorAll('#list-items .row, #list-items .gcard').forEach((el) => {
    el.classList.toggle('sel', el.dataset.name === S.selected && !searchFocused());
  });
}
export function syncFavStar(name) {
  const on = S.favSet.has(name);
  document.querySelectorAll('#list-items [data-name]').forEach((el) => {
    if (el.dataset.name !== name) return;
    el.querySelectorAll('.fav-btn').forEach((b) => {
      b.classList.toggle('on', on);
      b.title = on ? T('取消收藏') : T('收藏');
      b.setAttribute('aria-pressed', on ? 'true' : 'false');
    });
  });
}
export function reloadList() {
  listUi.gen++;
  resetRows();
  listUi.cache.clear();
  listUi.pending.clear();
  S.total = null;
  listUi.selIdx = null; // the old list position means nothing after a reload
  $('#list-wrap').scrollTop = 0;
  $('#list-items').innerHTML = '';
  $('#list-empty').classList.add('hidden');
  updateResultInfo();
  fetchChunk(0, listUi.gen);
}

async function fetchChunk(ci, gen) {
  if (listUi.pending.has(ci)) return;
  listUi.pending.add(ci);
  const offset = ci * CHUNK;
  const limit = ci === 0 ? FIRST_BATCH : CHUNK;
  try {
    const data = await api('/api/games?' + listParams(offset, limit));
    if (gen !== listUi.gen) return;
    S.total = data.total;
    (data.rows || []).forEach((row, i) => listUi.cache.set(offset + i, row));
    updateResultInfo();
    renderVisible();
    if (listUi.jumpFirst) { listUi.jumpFirst = false; selectFirstResult(); }
  } catch (e) {
    if (gen === listUi.gen) toast(T('加载列表失败'), e.message, 'err');
  } finally {
    // the marker belongs to the generation that issued the request: a stale response must not
    // clear the marker of the request that replaced it
    if (gen === listUi.gen) {
      listUi.pending.delete(ci);
      updateResultInfo(); // the empty state only shows once nothing is pending any more
    }
  }
}

export function updateResultInfo() {
  const el = $('#result-info');
  if (!el) return;
  if (S.total == null) { el.textContent = T('载入中…'); return; }
  el.textContent = `${fmtNum(S.total)} ${T('个结果')}`;
  const empty = S.total === 0 && listUi.cache.size === 0 && !listUi.pending.size;
  $('#list-empty').classList.toggle('hidden', !empty);
  updateStatusInfo();
}

// keep the row cache bounded: once it grows past the threshold, rows far away from the visible
// window are dropped (they are simply re-fetched when scrolled back)
function trimCache(centerIdx) {
  if (listUi.cache.size <= 1200) return;
  const KEEP = 600;
  for (const i of Array.from(listUi.cache.keys())) {
    if (Math.abs(i - centerIdx) > KEEP) listUi.cache.delete(i);
  }
}
function ensureChunks(from, to, gen) {
  const c0 = Math.max(0, Math.floor(from / CHUNK));
  const c1 = Math.floor(to / CHUNK);
  for (let c = c0; c <= c1; c++) {
    if (S.total != null && c * CHUNK >= S.total) continue;
    let missing = false;
    for (let i = c * CHUNK; i < Math.min((c + 1) * CHUNK, S.total ?? Infinity); i++) {
      if (!listUi.cache.has(i)) { missing = true; break; }
    }
    if (missing) fetchChunk(c, gen);
  }
}

// driver status marker: shape + colour (● Good / ◐ Imperfect / ▲ Preliminary) so the state
// does not depend on colour alone
const DRIVER_LABELS = ['Good', 'Imperfect', 'Preliminary'];
function driverDot(ds) {
  const i = ds === 0 ? 0 : ds === 1 ? 1 : 2;
  const cls = i === 0 ? 'ok' : i === 1 ? 'warn' : 'bad';
  const shape = i === 0
    ? '<circle cx="5" cy="5" r="3.3"/>'
    : i === 1
      ? '<path d="M5 1.7a3.3 3.3 0 0 0 0 6.6z"/><circle cx="5" cy="5" r="3.3" fill="none" stroke="currentColor" stroke-width="1.1"/>'
      : '<path d="M5 1.5l3.5 6.4H1.5z"/>';
  return `<span class="ds-dot ${cls}" title="${T('驱动状态')} · ${DRIVER_LABELS[i]}" role="img" aria-label="${DRIVER_LABELS[i]}"><svg viewBox="0 0 10 10" aria-hidden="true">${shape}</svg></span>`;
}

function romBadge(r) {
  const good = r.rg, total = r.r0, bad = r.rb;
  const missing = Math.max(0, total - good - bad);
  if (!r.au) return `<span class="badge rom" title="${T('未校验')}">ROM ?/${total}</span>`;
  if (bad === 0 && missing === 0) return `<span class="badge rom ok" title="${T('ROM 完整')}">ROM ${good}/${total}</span>`;
  if (bad > 0) return `<span class="badge rom bad" title="${T('CRC 不匹配')} ${bad}">ROM ${good}/${total} ⚠${bad}</span>`;
  return `<span class="badge rom warn" title="${T('缺少')} ${missing} ${T('个')}">ROM ${good}/${total}</span>`;
}

const MTYPE_NAME = [T('街机'), T('家用机'), T('系统'), T('设备')];
const MTYPE_CLS = ['arcade', 'console', 'system', 'device'];

// row icon: a missing icon (404) is remembered so scrolling back never requests it again; the
// set is capped so a huge library cannot grow it without bound (it is only a request cache)
const MISSING_ICONS_MAX = 4000;
function rememberMissingIcon(n) {
  if (listUi.missingIcons.size >= MISSING_ICONS_MAX) listUi.missingIcons.clear();
  listUi.missingIcons.add(n);
}
function iconHtml(n) {
  const letter = esc((n || '?')[0]);
  if (listUi.missingIcons.has(n)) return `<span class="fallback">${letter}</span>`;
  return `<img loading="lazy" src="/api/art/icon/${encodeURIComponent(n)}" data-ico="${esc(n)}" alt="">`;
}

function rowHtml(i, r) {
  const loc = r.l || '';
  const title = loc || r.d;
  const sub = loc ? r.d : '';
  const favOn = S.favSet.has(r.n);
  const fav = `<button class="fav-btn${favOn ? ' on' : ''}" title="${favOn ? T('取消收藏') : T('收藏')}" aria-pressed="${favOn}" tabindex="-1">★</button>`;
  const ico = `<div class="row-ico">${iconHtml(r.n)}</div>`;
  const mt = Number(r.mt) || 0;
  const res = r.w > 0 && r.h > 0
    ? `<span class="chip" title="${T('显示分辨率 / 刷新率')}">${r.w}×${r.h}${r.f > 0 ? ' @ ' + (Math.round(r.f * 100) / 100) + 'Hz' : ''}</span>`
    : '';
  const src = r.s ? `<span class="chip" title="${T('驱动来源')} ${esc(r.s)}">${esc(String(r.s).replace(/^.*\//, ''))}</span>` : '';
  const sv = r.sv ? `<span class="chip ok" title="${T('支持即时存档')}">${T('即时存档')}</span>` : '';
  // status badges only describe playable machines: a non-runnable machine (devices) has no
  // driver-status dot and no ROM badge, it gets one red 不可运行 badge instead; system boards
  // and devices (mt >= 2) do not show a ROM badge either
  const runnable = !!r.run;
  const dsDot = runnable ? driverDot(r.ds) : '';
  const rom = runnable && mt < 2 ? romBadge(r) : '';
  const norun = runnable ? '' : `<span class="badge bad norun" title="${T('驱动标记为不可运行')}">${T('不可运行')}</span>`;
  return `<div class="row ${S.selected === r.n && !searchFocused() ? 'sel' : ''} ${r.c ? 'cloned' : ''}" data-i="${i}" data-name="${esc(r.n)}" style="top:${i * UI.rowH}px">
    ${ico}
    <div class="row-main">
      <div class="row-title"><span class="t">${esc(title)}</span><span class="sub">${esc(sub)}</span></div>
      <div class="row-meta">
        <span class="rn">${esc(r.n)}</span>
        <span class="tag ${MTYPE_CLS[mt] || 'arcade'}">${MTYPE_NAME[mt] || T('街机')}</span>
        <span class="yr">${esc(r.y || '----')}</span>
        <span class="mfr">${esc(r.m || '')}</span>
        ${r.c ? `<span class="clone">${T('克隆自')} ${esc(r.c)}</span>` : ''}
      </div>
      <div class="row-tags">${res}${src}${sv}</div>
    </div>
    <div class="row-badges">
      ${fav}
      ${r.pc > 0 ? `<span class="badge" title="${T('已游玩 {n} 次', { n: r.pc })}">${T('已玩')} ${r.pc}</span>` : ''}
      ${r.rv && r.rt !== 0 ? `<span class="badge rate ${r.rt > 0 ? 'ok' : 'bad'}" title="${T('好玩度 {n}（-10 ~ 10）', { n: r.rt })}">${T('好玩度')} ${r.rt}</span>` : ''}
      ${dsDot}
      ${norun}
      ${rom}
      ${r.c0 > 0 ? `<span class="badge ${r.cg >= r.c0 ? 'ok' : 'warn'}" title="CHD">CHD ${r.cg}/${r.c0}</span>` : ''}
      ${r.hs ? `<span class="badge accent" title="${T('含采样音效')}">SMP</span>` : ''}
      ${r.p > 0 ? `<span class="badge" title="${T('玩家人数')}">${r.p}P</span>` : ''}
    </div>
  </div>`;
}

function gridCardHtml(i, r, width) {
  const loc = r.l || '';
  const title = loc || r.d;
  const sub = loc ? r.d : (r.m || '');
  const favOn = S.favSet.has(r.n);
  const fav = `<button class="fav-btn g-fav${favOn ? ' on' : ''}" title="${favOn ? T('取消收藏') : T('收藏')}" aria-pressed="${favOn}" tabindex="-1">★</button>`;
  return `<div class="gcard ${S.selected === r.n && !searchFocused() ? 'sel' : ''}" data-i="${i}" data-name="${esc(r.n)}" style="width:${width}px">
    ${fav}
    <div class="gcard-art">
      <img loading="lazy" src="/api/art/title/${encodeURIComponent(r.n)}" data-gart="${esc(r.n)}" alt="">
      <span class="gplay">▶</span>
    </div>
    <div class="gcard-body">
      <div class="gcard-title">${esc(title)}</div>
      <div class="gcard-sub">${esc(sub)}</div>
      <div class="gcard-meta">${r.run ? driverDot(r.ds) : `<span class="gcard-norun">${T('不可运行')}</span>`}<span>${esc(r.y || '----')}</span><span style="flex:1"></span><span>${esc(r.n)}</span></div>
    </div>
  </div>`;
}

// image fallbacks (replaces inline onerror attributes):
//   row icon   -> letter
//   grid cover -> snap -> letter
function onImgError(e) {
  const img = e.target;
  if (!img || img.tagName !== 'IMG') return;
  if (img.dataset.ico) {
    const n = img.dataset.ico;
    rememberMissingIcon(n);
    const ico = img.closest('.row-ico');
    if (ico) ico.innerHTML = `<span class="fallback">${esc((n || '?')[0])}</span>`;
    return;
  }
  if (img.dataset.gart) {
    const n = img.dataset.gart;
    if (!img.dataset.tried) { img.dataset.tried = '1'; img.src = '/api/art/snap/' + encodeURIComponent(n); return; }
    const art = img.closest('.gcard-art');
    if (art) art.innerHTML = `<span class="fallback">${esc((n || '?')[0].toUpperCase())}</span>`;
  }
}
document.addEventListener('error', onImgError, true);

// incremental (keyed) virtual list state: rows/cards are created once and reused while scrolling,
// so scrolling never rebuilds the visible window (no flicker, no image re-requests).

function resetRows() {
  listUi.rowMap.clear(); listUi.gridMap.clear();
  listUi.mode = ''; listUi.colsSig = ''; listUi.renderedTotal = -1; listUi.selKey = '';
}

function renderVisible() {
  if (listUi.rafPending) return;
  listUi.rafPending = true;
  requestAnimationFrame(() => { listUi.rafPending = false; doRenderVisible(); });
}

export function doRenderVisible() {
  const wrap = $('#list-wrap');
  const items = $('#list-items');
  if (S.total == null) return;
  const gen = listUi.gen;
  if (S.total === 0) {
    items.innerHTML = ''; listUi.rowMap.clear(); listUi.gridMap.clear(); listUi.mode = ''; items.style.height = '0px';
    updateResultInfo(); return;
  }
  if (listUi.mode !== S.view || listUi.renderedTotal !== S.total) {
    items.innerHTML = ''; listUi.rowMap.clear(); listUi.gridMap.clear();
    listUi.mode = S.view; listUi.renderedTotal = S.total; listUi.colsSig = '';
  }
  const st = wrap.scrollTop;
  const vh = wrap.clientHeight || 600;

  if (S.view === 'list') {
    if (items.className !== 'list-items') items.className = 'list-items';
    const hpx = (S.total * UI.rowH) + 'px';
    if (items.style.height !== hpx) items.style.height = hpx;
    const start = Math.max(0, Math.floor(st / UI.rowH) - 2);
    const end = Math.min(S.total, Math.ceil((st + vh) / UI.rowH) + 4);
    ensureChunks(start, Math.min(S.total, end + 120), gen); // prefetch a couple of screens ahead
    trimCache(Math.floor((st + vh / 2) / UI.rowH));
    for (const [i, el] of listUi.rowMap) { if (i < start || i >= end) { el.remove(); listUi.rowMap.delete(i); } }
    for (let i = start; i < end; i++) {
      const r = listUi.cache.get(i);
      let el = listUi.rowMap.get(i);
      if (el && el._skel && r) {
        const n = htmlToEl(rowHtml(i, r));
        el.replaceWith(n); listUi.rowMap.set(i, n); continue;
      }
      if (el) continue;
      el = r ? htmlToEl(rowHtml(i, r)) : htmlToEl(`<div class="row skeleton" style="top:${i * UI.rowH}px;opacity:.35"></div>`);
      if (!r) el._skel = true;
      items.appendChild(el);
      listUi.rowMap.set(i, el);
    }
    syncSelection();
  } else {
    if (items.className !== 'grid-items') items.className = 'grid-items';
    const w = wrap.clientWidth - 8;
    const cols = Math.max(1, Math.floor((w + 12) / (218 + 12)));
    const cardW = Math.floor((w - (cols - 1) * 12) / cols);
    const blockH = 226;
    const totalBlocks = Math.ceil(S.total / cols);
    // virtual grid: the container spans every block so the scrollbar reflects the whole list,
    // while only the blocks around the viewport exist in the DOM (absolutely positioned by top).
    const ghpx = (totalBlocks * blockH + 12) + 'px';
    if (items.style.height !== ghpx) items.style.height = ghpx;
    const b0 = Math.max(0, Math.floor(st / blockH) - 1);
    const b1 = Math.min(totalBlocks, Math.ceil((st + vh) / blockH) + 2);
    ensureChunks(b0 * cols, Math.min(S.total, (b1 + 2) * cols), gen); // prefetch two blocks ahead
    trimCache(Math.floor(((st + vh / 2) / blockH) * cols));
    const colsSig = cols + '|' + cardW;
    if (listUi.colsSig !== colsSig) { items.innerHTML = ''; listUi.gridMap.clear(); listUi.colsSig = colsSig; }
    for (const [b, el] of listUi.gridMap) { if (b < b0 || b >= b1) { el.remove(); listUi.gridMap.delete(b); } }
    let ref = null;
    for (let b = b0; b < b1; b++) {
      let sig = '';
      for (let k = 0; k < cols; k++) {
        const i = b * cols + k;
        if (i >= S.total) break;
        sig += listUi.cache.has(i) ? '1' : '0';
      }
      let el = listUi.gridMap.get(b);
      if (!el || el._sig !== sig) {
        let html = `<div class="grow" style="top:${b * blockH}px">`;
        for (let k = 0; k < cols; k++) {
          const i = b * cols + k;
          if (i >= S.total) break;
          const r = listUi.cache.get(i);
          html += r ? gridCardHtml(i, r, cardW) : `<div class="gcard skeleton" style="width:${cardW}px;height:214px;opacity:.35"></div>`;
        }
        html += `</div>`;
        const n = htmlToEl(html);
        n._sig = sig;
        if (el) { el.replaceWith(n); listUi.gridMap.set(b, n); el = n; } else { el = n; listUi.gridMap.set(b, el); }
      }
      const want = ref ? ref.nextElementSibling : items.firstElementChild;
      if (el !== want) items.insertBefore(el, want);
      ref = el;
    }
    syncSelection();
  }
}

/* ---------------- keyboard selection helpers ---------------- */
// ArrowDown in the search box: select the first row of the list and hand the keyboard over to
// the list (so the following arrows move through the results)
export function selectFirstResult() {
  if (!(S.total > 0)) return false;
  $('#list-wrap').scrollTop = 0;
  listUi.selIdx = 0;
  const inp = $('#search');
  if (inp) inp.blur();
  const r = listUi.cache.get(0);
  if (r) bus.selectMachine(r.n);
  else fetchChunk(0, listUi.gen).then(() => { const rr = listUi.cache.get(0); if (rr) bus.selectMachine(rr.n); });
  return true;
}
// the search box asked for the first result before it arrived: select it when the list lands
export function requestJumpFirst() { listUi.jumpFirst = true; }

function gridCols() {
  const w = $('#list-wrap').clientWidth - 8;
  return Math.max(1, Math.floor((w + 12) / (218 + 12)));
}

export function stepSelection(delta) {
  if (S.total == null || S.total === 0) return;
  let idx = -1;
  for (const [i, r] of listUi.cache) if (r.n === S.selected) { idx = i; break; }
  if (idx < 0 && Number.isFinite(listUi.selIdx) && listUi.selIdx < S.total) idx = listUi.selIdx; // selected row may have been evicted from the cache
  if (delta < 0 && idx === 0) { const inp = $('#search'); if (inp) { inp.focus(); if (inp.value) inp.select(); } return; } // ArrowUp on the first row goes back to the search box
  if (idx < 0) idx = 0; else idx = Math.max(0, Math.min(S.total - 1, idx + delta));
  listUi.selIdx = idx; // keep the fallback position in sync with keyboard moves too
  const r = listUi.cache.get(idx);
  const wrap = $('#list-wrap');
  const targetTop = S.view === 'list' ? idx * UI.rowH : Math.floor(idx / Math.max(1, gridCols())) * 226;
  if (targetTop < wrap.scrollTop + 40 || targetTop > wrap.scrollTop + wrap.clientHeight - 80) wrap.scrollTop = Math.max(0, targetTop - 80);
  if (r) bus.selectMachine(r.n);
  else { fetchChunk(Math.floor(idx / CHUNK), listUi.gen).then(() => { const rr = listUi.cache.get(idx); if (rr) bus.selectMachine(rr.n); }); }
}

$('#list-wrap').addEventListener('scroll', () => renderVisible(), { passive: true });
window.addEventListener('resize', debounce(() => renderVisible(), 100));

$('#list-wrap').addEventListener('click', (e) => {
  const star = e.target.closest('.fav-btn');
  if (star) {
    const host = star.closest('[data-name]');
    if (host) bus.toggleFav(host.dataset.name);
    return;
  }
  const el = e.target.closest('.row,.gcard');
  if (!el) return;
  const name = el.dataset.name;
  if (e.target.closest('.gplay')) { bus.runMachine(name); return; }
  const idx = Number(el.dataset.i);
  if (Number.isFinite(idx)) listUi.selIdx = idx;
  bus.selectMachine(name);
});
$('#list-wrap').addEventListener('dblclick', (e) => {
  if (e.target.closest('.fav-btn')) return;
  const el = e.target.closest('.row,.gcard');
  if (!el) return;
  bus.runMachine(el.dataset.name);
});

Object.assign(bus, { reloadList, syncSelection, syncFavStar, doRenderVisible, updateResultInfo, selectFirstResult, stepSelection, requestJumpFirst });

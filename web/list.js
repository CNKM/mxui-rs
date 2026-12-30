'use strict';
/* games list: paging, virtual scrolling, row / card markup */
/* ---------------- games list ---------------- */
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
  p.set('sort', S.sort);
  p.set('asc', S.asc ? '1' : '0');
  p.set('offset', offset);
  p.set('limit', limit);
  if (offset > 0 && S.total != null) p.set('total', S.total);
  return p.toString();
}

// the row highlight only belongs to the list while the keyboard is not in the search box
function searchFocused() { return document.activeElement === $('#search'); }
// selection-only update: toggle the .sel class in place, never rebuild the visible rows
function syncSelection() {
  document.querySelectorAll('#list-items .row, #list-items .gcard').forEach((el) => {
    el.classList.toggle('sel', el.dataset.name === S.selected && !searchFocused());
  });
}
function syncFavStar(name) {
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
function reloadList() {
  UI.listGen++;
  resetRows();
  UI.dataVer++;
  S.cache.clear();
  S.pending.clear();
  S.total = null;
  S.selIdx = null; // the old list position means nothing after a reload
  $('#list-wrap').scrollTop = 0;
  $('#list-items').innerHTML = '';
  $('#list-empty').classList.add('hidden');
  updateResultInfo();
  fetchChunk(0, UI.listGen);
}

async function fetchChunk(ci, gen) {
  if (S.pending.has(ci)) return;
  S.pending.add(ci);
  const offset = ci * CHUNK;
  const limit = ci === 0 ? FIRST_BATCH : CHUNK;
  try {
    const data = await api('/api/games?' + listParams(offset, limit));
    if (gen !== UI.listGen) return;
    S.total = data.total;
    if (data.rows && data.rows.length) UI.dataVer++;
    (data.rows || []).forEach((row, i) => S.cache.set(offset + i, row));
    updateResultInfo();
    renderVisible();
    if (UI.jumpFirstOnLoad) { UI.jumpFirstOnLoad = false; selectFirstResult(); }
  } catch (e) {
    if (gen === UI.listGen) toast(T('加载列表失败'), e.message, 'err');
  } finally {
    // the marker belongs to the generation that issued the request: a stale response must not
    // clear the marker of the request that replaced it
    if (gen === UI.listGen) {
      S.pending.delete(ci);
      updateResultInfo(); // the empty state only shows once nothing is pending any more
    }
  }
}

function updateResultInfo() {
  const el = $('#result-info');
  if (!el) return;
  if (S.total == null) { el.textContent = T('载入中…'); return; }
  const shown = S.cache.size;
  el.textContent = `${fmtNum(S.total)} ${T('个结果')}`;
  const empty = S.total === 0 && S.cache.size === 0 && !S.pending.size;
  $('#list-empty').classList.toggle('hidden', !empty);
}

// keep the row cache bounded: once it grows past the threshold, rows far away from the visible
// window are dropped (they are simply re-fetched when scrolled back)
function trimCache(centerIdx) {
  if (S.cache.size <= 1200) return;
  const KEEP = 600;
  for (const i of Array.from(S.cache.keys())) {
    if (Math.abs(i - centerIdx) > KEEP) S.cache.delete(i);
  }
}
function ensureChunks(from, to, gen) {
  const c0 = Math.max(0, Math.floor(from / CHUNK));
  const c1 = Math.floor(to / CHUNK);
  for (let c = c0; c <= c1; c++) {
    if (S.total != null && c * CHUNK >= S.total) continue;
    let missing = false;
    for (let i = c * CHUNK; i < Math.min((c + 1) * CHUNK, S.total ?? Infinity); i++) {
      if (!S.cache.has(i)) { missing = true; break; }
    }
    if (missing) fetchChunk(c, gen);
  }
}

function driverDot(ds) {
  return ds === 0 ? '<span class="dot ok" title="Good"></span>' : ds === 1 ? '<span class="dot warn" title="Imperfect"></span>' : '<span class="dot bad" title="Preliminary"></span>';
}

function romBadge(r) {
  const good = r.rg, total = r.r0, bad = r.rb;
  const missing = Math.max(0, total - good - bad);
  if (!r.au) return `<span class="badge" title="${T('未校验')}">ROM ?/${total}</span>`;
  if (bad === 0 && missing === 0) return `<span class="badge ok" title="${T('ROM 完整')}">ROM ${good}/${total}</span>`;
  if (bad > 0) return `<span class="badge bad" title="${T('CRC 不匹配')} ${bad}">ROM ${good}/${total} ⚠${bad}</span>`;
  return `<span class="badge warn" title="${T('缺少')} ${missing} ${T('个')}">ROM ${good}/${total}</span>`;
}

const MTYPE_NAME = [T('街机'), T('家用机'), T('系统'), T('设备')];
const MTYPE_CLS = ['arcade', 'console', 'system', 'device'];
function rowHtml(i, r) {
  const loc = r.l || '';
  const title = loc || r.d;
  const sub = loc ? r.d : '';
  const favOn = S.favSet.has(r.n);
  const fav = `<button class="fav-btn${favOn ? ' on' : ''}" title="${favOn ? T('取消收藏') : T('收藏')}" aria-pressed="${favOn}" tabindex="-1">★</button>`;
  const ico = `<div class="row-ico"><img loading="lazy" src="/api/art/icon/${encodeURIComponent(r.n)}" onerror="this.parentNode.innerHTML='<span class=&quot;fallback&quot;>${esc((r.n || '?')[0])}</span>'"></div>`;
  const mt = Number(r.mt) || 0;
  const res = r.w > 0 && r.h > 0
    ? `<span class="chip" title="${T('显示分辨率 / 刷新率')}">${r.w}×${r.h}${r.f > 0 ? ' @ ' + (Math.round(r.f * 100) / 100) + 'Hz' : ''}</span>`
    : '';
  const src = r.s ? `<span class="chip" title="${T('驱动来源')} ${esc(r.s)}">${esc(String(r.s).replace(/^.*\//, ''))}</span>` : '';
  const sv = r.sv ? `<span class="chip ok" title="${T('支持即时存档')}">${T('即时存档')}</span>` : '';
  const norun = r.run ? '' : `<span class="chip bad" title="${T('驱动标记为不可运行')}">${T('不可运行')}</span>`;
  return `<div class="row ${S.selected === r.n && !searchFocused() ? 'sel' : ''} ${r.c ? 'cloned' : ''}" data-i="${i}" data-name="${esc(r.n)}" style="top:${i * UI.rowH}px">
    ${ico}
    <div class="row-main">
      <div class="row-title"><span class="t">${esc(title)}</span><span class="sub">${esc(sub)}</span></div>
      <div class="row-meta">
        <span class="rn">${esc(r.n)}</span>
        <span class="tag ${MTYPE_CLS[mt] || 'arcade'}">${MTYPE_NAME[mt] || T('街机')}</span>
        <span>${esc(r.y || '----')}</span>
        <span class="mfr">${esc(r.m || '')}</span>
        ${r.c ? `<span>${T('克隆自')} ${esc(r.c)}</span>` : ''}
      </div>
      <div class="row-tags">${res}${src}${sv}${norun}</div>
    </div>
    <div class="row-badges">
      ${fav}
      ${r.pc > 0 ? `<span class="badge" title="${T('已游玩 {n} 次', { n: r.pc })}">${T('已玩')} ${r.pc}</span>` : ''}
      ${r.rv && r.rt !== 0 ? `<span class="badge rate ${r.rt > 0 ? 'ok' : 'bad'}" title="${T('好玩度 {n}（-10 ~ 10）', { n: r.rt })}">${T('好玩度')} ${r.rt}</span>` : ''}
      ${driverDot(r.ds)}
      ${romBadge(r)}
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
      <img loading="lazy" src="/api/art/title/${encodeURIComponent(r.n)}" onerror="this.onerror=null;this.src='/api/art/snap/${encodeURIComponent(r.n)}';this.onerror=function(){this.parentNode.innerHTML='<span class=&quot;fallback&quot;>${esc((r.n || '?')[0].toUpperCase())}</span>'}">
      <span class="gplay">▶</span>
    </div>
    <div class="gcard-body">
      <div class="gcard-title">${esc(title)}</div>
      <div class="gcard-sub">${esc(sub)}</div>
      <div class="gcard-meta">${driverDot(r.ds)}<span>${esc(r.y || '----')}</span><span style="flex:1"></span><span>${esc(r.n)}</span></div>
    </div>
  </div>`;
}

// incremental (keyed) virtual list state: rows/cards are created once and reused while scrolling,
// so scrolling never rebuilds the visible window (no flicker, no image re-requests).

function resetRows() {
  UI.rowMap.clear(); UI.gridMap.clear();
  UI.listMode = ''; UI.listColsSig = ''; UI.listTotal = -1;
  UI.lastRenderKey = '';
}

function htmlToEl(html) {
  const t = document.createElement('template');
  t.innerHTML = html.trim();
  return t.content.firstElementChild;
}

function renderVisible() {
  if (UI.rafPending) return;
  UI.rafPending = true;
  requestAnimationFrame(() => { UI.rafPending = false; doRenderVisible(); });
}

function doRenderVisible() {
  const wrap = $('#list-wrap');
  const items = $('#list-items');
  if (S.total == null) return;
  const gen = UI.listGen;
  if (S.total === 0) {
    items.innerHTML = ''; UI.rowMap.clear(); UI.gridMap.clear(); UI.listMode = ''; items.style.height = '0px';
    updateResultInfo(); return;
  }
  if (UI.listMode !== S.view || UI.listTotal !== S.total) {
    items.innerHTML = ''; UI.rowMap.clear(); UI.gridMap.clear();
    UI.listMode = S.view; UI.listTotal = S.total; UI.listColsSig = '';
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
    for (const [i, el] of UI.rowMap) { if (i < start || i >= end) { el.remove(); UI.rowMap.delete(i); } }
    for (let i = start; i < end; i++) {
      const r = S.cache.get(i);
      let el = UI.rowMap.get(i);
      if (el && el._skel && r) {
        const n = htmlToEl(rowHtml(i, r));
        el.replaceWith(n); UI.rowMap.set(i, n); continue;
      }
      if (el) continue;
      el = r ? htmlToEl(rowHtml(i, r)) : htmlToEl(`<div class="row skeleton" style="top:${i * UI.rowH}px;opacity:.35"></div>`);
      if (!r) el._skel = true;
      items.appendChild(el);
      UI.rowMap.set(i, el);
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
    if (UI.listColsSig !== colsSig) { items.innerHTML = ''; UI.gridMap.clear(); UI.listColsSig = colsSig; }
    for (const [b, el] of UI.gridMap) { if (b < b0 || b >= b1) { el.remove(); UI.gridMap.delete(b); } }
    let ref = null;
    for (let b = b0; b < b1; b++) {
      let sig = '';
      for (let k = 0; k < cols; k++) {
        const i = b * cols + k;
        if (i >= S.total) break;
        sig += S.cache.has(i) ? '1' : '0';
      }
      let el = UI.gridMap.get(b);
      if (!el || el._sig !== sig) {
        let html = `<div class="grow" style="top:${b * blockH}px">`;
        for (let k = 0; k < cols; k++) {
          const i = b * cols + k;
          if (i >= S.total) break;
          const r = S.cache.get(i);
          html += r ? gridCardHtml(i, r, cardW) : `<div class="gcard skeleton" style="width:${cardW}px;height:214px;opacity:.35"></div>`;
        }
        html += `</div>`;
        const n = htmlToEl(html);
        n._sig = sig;
        if (el) { el.replaceWith(n); UI.gridMap.set(b, n); el = n; } else { el = n; UI.gridMap.set(b, el); }
      }
      const want = ref ? ref.nextElementSibling : items.firstElementChild;
      if (el !== want) items.insertBefore(el, want);
      ref = el;
    }
    syncSelection();
  }
}

$('#list-wrap').addEventListener('scroll', () => renderVisible(), { passive: true });
window.addEventListener('resize', () => renderVisible());

$('#list-wrap').addEventListener('click', (e) => {
  const star = e.target.closest('.fav-btn');
  if (star) {
    const host = star.closest('[data-name]');
    if (host) toggleFav(host.dataset.name);
    return;
  }
  const el = e.target.closest('.row,.gcard');
  if (!el) return;
  const name = el.dataset.name;
  if (e.target.closest('.gplay')) { runMachine(name); return; }
  const idx = Number(el.dataset.i);
  if (Number.isFinite(idx)) S.selIdx = idx;
  selectMachine(name);
});
$('#list-wrap').addEventListener('dblclick', (e) => {
  if (e.target.closest('.fav-btn')) return;
  const el = e.target.closest('.row,.gcard');
  if (!el) return;
  runMachine(el.dataset.name);
});

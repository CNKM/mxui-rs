'use strict';
/* ============================================================
   MXUI·RS frontend (vanilla ES2020, no deps)
   ============================================================ */
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const fmtNum = (n) => (Number(n) || 0).toLocaleString('en-US');
const fmtSize = (b) => {
  b = Number(b) || 0;
  if (b >= 1 << 30) return (b / (1 << 30)).toFixed(2) + ' GB';
  if (b >= 1 << 20) return (b / (1 << 20)).toFixed(2) + ' MB';
  if (b >= 1024) return (b / 1024).toFixed(1) + ' KB';
  return b + ' B';
};
const debounce = (fn, ms) => { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; };

async function api(path, opts) {
  const r = await fetch(path, opts);
  if (!r.ok) {
    let m = r.status + ' ' + r.statusText;
    try { const j = await r.json(); if (j.error) m = j.error; } catch {}
    throw new Error(m);
  }
  const ct = r.headers.get('content-type') || '';
  if (ct.includes('json')) return r.json();
  return r.text();
}

const ICON_MIN = 24, ICON_MAX = 96, ICON_DEFAULT = 32;
let ROW_H = ICON_DEFAULT + 28; // list row height in px = icon size + 28 (kept in sync with --row-h by applyIconSize)
let iconSize = ICON_DEFAULT; // live list icon size in px (what the settings page edits)
function clampIconSize(v) {
  const n = Math.round(Number(v));
  return Math.max(ICON_MIN, Math.min(ICON_MAX, Number.isFinite(n) ? n : ICON_DEFAULT));
}
// single source of truth for the list icon size: CSS vars for the rows, ROW_H for the virtual list
function applyIconSize(v) {
  const px = clampIconSize(v);
  const changed = px !== iconSize;
  iconSize = px;
  ROW_H = px + 28;
  const root = document.documentElement.style;
  root.setProperty('--icon-size', px + 'px');
  root.setProperty('--row-h', ROW_H + 'px');
  return changed;
}
const CHUNK = 60;
const FIRST_BATCH = 300; // first list request loads several screens at once so rows are filled right away

const S = {
  info: null,
  cfg: {},
  folders: [],
  favSet: new Set(),
  folder: 'all',
  q: '',
  filters: { mt: 15, rt: 3, ds: 7, ct: 3, me: 3, st: 3, chd: 3 },
  sort: 'desc',
  asc: true,
  view: 'list',
  total: null,
  cache: new Map(),
  pending: new Set(),
  selected: null,
  detail: null,
  infoTexts: null,
  artKinds: null,
  selIdx: null,
  detailTab: 'art',
  running: null,
  lastExitAt: 0,
  busy: false,
  heroName: null,
  hero: null,
  folderOpen: new Set(),
  folderShowAll: new Set(),
  railQuery: '',
  update: null,
};

/* ---------------- toast ---------------- */
function toast(title, msg = '', type = '') {
  const root = $('#toast-root');
  const el = document.createElement('div');
  el.className = 'toast ' + type;
  const icon = type === 'ok' ? '✓' : type === 'err' ? '✕' : 'ℹ';
  el.innerHTML = `<div class="ti">${icon}</div><div style="min-width:0"><b>${esc(title)}</b>${msg ? `<small>${esc(msg)}</small>` : ''}</div>`;
  root.appendChild(el);
  setTimeout(() => { el.style.transition = 'opacity .3s, transform .3s'; el.style.opacity = '0'; el.style.transform = 'translateY(6px)'; setTimeout(() => el.remove(), 320); }, type === 'err' ? 7000 : 3600);
}

/* ---------------- modal ---------------- */
function openModal(html, { wide = false, onClose = null, cls = '' } = {}) {
  const root = $('#modal-root');
  const back = document.createElement('div');
  back.className = 'modal-backdrop';
  back.innerHTML = `<div class="modal glass ${cls}" style="${wide ? 'width:min(1040px,calc(100vw - 48px))' : ''}">${html}</div>`;
  back.addEventListener('mousedown', (e) => { if (e.target === back) closeModal(); });
  root.appendChild(back);
  back._onClose = onClose;
  enhanceControls(back);
  return back;
}
let modalLocked = false; // true while a modal must stay open (e.g. ROM audit in progress)
function closeModal(force = false) {
  if (modalLocked && !force) return;
  closeCSelect();
  const root = $('#modal-root');
  const last = root.lastElementChild;
  if (!last) return;
  if (last._onClose) try { last._onClose(); } catch {}
  last.remove();
}
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') {
    if (openCSelect) { closeCSelect(); return; }
    if (!$('#lightbox').classList.contains('hidden')) { $('#lightbox').classList.add('hidden'); return; }
    if ($('#modal-root').lastElementChild) { closeModal(); return; }
    if (document.activeElement === $('#search') && $('#search').value) { $('#search').value = ''; onSearchInput(); return; }
  }
});

/* ---------------- status ---------------- */
function setStatus(text, kind = 'ok') {
  $('#status-text').textContent = text;
  const d = $('#status-dot');
  d.className = 'pulse-dot' + (kind === 'busy' ? ' busy' : kind === 'err' ? ' err' : '');
}

const STAGE_LABEL = {
  init: T('正在初始化数据库'),
  listxml: T('正在读取 MAME 机台列表 (-listxml)'),
  'db-import': T('正在写入 SQLite 数据库'),
  dats: T('正在导入 DAT 资料'),
  names: T('正在导入游戏名称列表'),
  'roms-index': T('正在索引 ROM 压缩包'),
  audit: T('正在校验 ROM'),
};

/* ---------------- state poll ---------------- */
let pollTimer = null;
let lastCount = -1;
let lastErrMsg = '';
async function pollState() {
  try {
    const st = await api('/api/state');
    const first = !S.info;
    S.info = st;
    S.cfg = st.config;
    if (st.version) document.querySelectorAll('.app-ver').forEach((el) => { el.textContent = 'v' + st.version; });
    if (first) applyConfigToUi();

    // progress / status (the progress bar lives in the 校验 ROM popup, not in the footer)
    const prog = st.progress || {};
    if (!st.mame_exe_exists) {
      setStatus(T('未找到 MAME，请打开设置'), 'err');
    } else if (prog.stage === 'error' || prog.stage === 'audit-error') {
      setStatus(T('出错：') + String(prog.msg || T('未知错误')).split('\n')[0].slice(0, 60), 'err');
    } else if (prog.stage && prog.stage !== 'idle') {
      setStatus(STAGE_LABEL[prog.stage] || prog.stage, 'busy');
    } else if (!st.running) {
      setStatus(st.machine_count > 0 ? T('就绪') : T('准备中…'), st.machine_count > 0 ? 'ok' : 'busy');
    }
    // surface a background failure once (the boot overlay shows the details itself while visible)
    if (prog.stage === 'error') {
      if (prog.msg !== lastErrMsg) {
        lastErrMsg = prog.msg || '';
        if (!document.querySelector('#boot-modal')) toast(T('出错'), String(prog.msg || T('未知错误')), 'err');
      }
    } else {
      lastErrMsg = '';
    }
    updateBootModal(st, prog);
    updateAuditModal(st, prog);
    updateNamesModal(st, prog);

    // running
    const r = st.running;
    const runEl = $('#status-running');
    const stopBtn = $('#btn-stop');
    if (r) {
      runEl.innerHTML = `<span class="run-pill"><span class="dot ok"></span>${T('运行中 ·')} ${esc(r.name)}</span>`;
      stopBtn.classList.remove('hidden');
      S.running = r;
    } else {
      runEl.innerHTML = '';
      stopBtn.classList.add('hidden');
      S.running = null;
    }

    // exit notifications
    if (st.last_exit && st.last_exit.at !== S.lastExitAt) {
      if (S.lastExitAt !== 0 || !first) {
        const le = st.last_exit;
        if (le.code === 0) toast(T('已退出：{name}', { name: le.name }), T('进程正常结束'), 'ok');
        else toast(T('进程退出（代码 {code}）：{name}', { code: le.code, name: le.name }), (le.stderr || le.stdout || '').slice(-500), 'err');
      }
      S.lastExitAt = st.last_exit.at;
    }

    // counts changed (import / audit finished)
    if (st.machine_count !== lastCount) {
      lastCount = st.machine_count;
      $('#rail-count').textContent = fmtNum(st.machine_count) + T(' 台');
      $('#rail-build').textContent = st.build ? ('MAME ' + st.build.split(' ')[0]) : 'MAME —';
      if (!first) { await loadFolders(); reloadList(); }
    }
    if (st.busy !== S.busy) {
      S.busy = st.busy;
      if (!st.busy && !first) { await loadFolders(); reloadList(); loadHero(); }
    }
    // ROM 校验结束：结果在弹窗里显示（弹窗没开时用 toast），并刷新计数
    if (st.audit_at && S.auditAt !== undefined && st.audit_at !== S.auditAt) {
      const sm = st.audit_summary;
      if (sm && !auditUi.open) {
        toast(T('ROM 校验完成'), `${T('可运行')} ${fmtNum(sm.available)} ${T('台 /')} ${fmtNum(sm.machines)} ${T('台 · ROM 完整')} ${fmtNum(sm.roms_good)}/${fmtNum(sm.roms_total)} ${T('· 缺 ROM')} ${fmtNum(sm.missing)} ${T('台 · 坏 ROM')} ${fmtNum(sm.bad)} ${T('台')}`, 'ok');
      }
      await loadFolders(); reloadList(); loadHero();
    }
    if (st.audit_at) S.auditAt = st.audit_at;
    if (first) {
      $('#rail-count').textContent = fmtNum(st.machine_count) + T(' 台');
      $('#rail-build').textContent = st.build ? ('MAME ' + st.build.split(' ')[0]) : 'MAME —';
    }
    if (document.querySelector('#about-upd')) {
      try { S.update = await api('/api/update'); } catch (e) {}
      syncAboutBadge();
    }
  } catch (e) {
    setStatus(T('无法连接后端'), 'err');
  } finally {
    pollTimer = setTimeout(pollState, S.running || S.busy ? 900 : 2500);
  }
}

function applyConfigToUi() {
  const cfg = S.cfg || {};
  S.view = cfg.view === 'grid' ? 'grid' : 'list';
  $$('#view-seg button').forEach((b) => b.classList.toggle('active', b.dataset.view === S.view));
  $('#sort').value = S.sort;
  applyIconSize(cfg.icon_size || ICON_DEFAULT);
  applyRailState(!!cfg.rail_collapsed);
}
function applyRailState(collapsed) {
  const lay = $('#layout');
  if (lay) lay.classList.toggle('rail-collapsed', collapsed);
  const rb = $('#btn-rail');
  if (rb) {
    rb.classList.toggle('active', !collapsed);
    rb.title = collapsed ? T('展开左侧栏') : T('收起左侧栏');
    rb.setAttribute('aria-pressed', String(!collapsed));
  }
  renderCurFolder(); // the chip's hint depends on whether the rail is visible
}
// when the rail opens, reveal the current category: open the group that holds the selected
// child, or the group itself when the current category is a group row
function revealActiveFolder() {
  if (S.folder && S.folder !== 'all') {
    for (const f of S.folders) {
      if (f.id === S.folder && f.children) { S.folderOpen.add(f.id); break; }
      if (f.children && f.children.some((c) => c.id === S.folder)) { S.folderOpen.add(f.id); break; }
    }
  }
  renderRail();
}
// write one small change into the saved config without clobbering the other fields: read the
// current file back first, merge, save (the backend serializes all config writes)
async function persistSetting(patch) {
  try {
    const cur = await (await fetch('/api/settings')).json();
    const r = await api('/api/settings', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(Object.assign({}, cur, patch)) });
    if (r && r.ok && S.cfg) Object.assign(S.cfg, patch);
    return !!(r && r.ok);
  } catch (e) { toast(T('保存失败'), e.message, 'err'); return false; }
}
async function toggleRail() {
  const lay = $('#layout');
  if (!lay) return;
  const collapsed = !lay.classList.contains('rail-collapsed');
  applyRailState(collapsed);
  if (!collapsed) revealActiveFolder();
  if (S.cfg) S.cfg.rail_collapsed = collapsed;
  requestAnimationFrame(() => doRenderVisible());
  try {
    const cfg = await (await fetch('/api/settings')).json();
    cfg.rail_collapsed = collapsed;
    await api('/api/settings', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(cfg) });
  } catch (e) { toast(T('保存失败'), e.message, 'err'); }
}

/* ---------------- folders / rail ---------------- */
async function loadFolders() {
  try {
    const data = await api('/api/folders');
    S.folders = data.folders || [];
    S.favSet = new Set(data.favorites || []);
    renderRail();
    updateResultInfo();
  } catch (e) { /* ignore */ }
}

// pick the label for the current interface language (used for the bilingual folder tree)
function L(zh, en) { return window.LANG_CODE === 'en' && en ? en : zh; }

/* rail icons: inline SVG with one stroke weight; leaves get semantic icons (no triangles),
   expandable groups get only a chevron caret */
const RAIL_ICON = {
  all: '<rect x="3.5" y="3.5" width="7" height="7" rx="1.6"/><rect x="13.5" y="3.5" width="7" height="7" rx="1.6"/><rect x="3.5" y="13.5" width="7" height="7" rx="1.6"/><rect x="13.5" y="13.5" width="7" height="7" rx="1.6"/>',
  favorite: '<path d="M12 3.8l2.55 5.2 5.7.8-4.15 4 1 5.7L12 16.8l-5.1 2.7 1-5.7-4.15-4 5.7-.8z"/>',
  available: '<circle cx="12" cy="12" r="8.5"/><path d="M8.2 12.3l2.7 2.7 4.9-5.2"/>',
  unavailable: '<circle cx="12" cy="12" r="8.5"/><path d="M8.2 12h7.6"/>',
};
const RAIL_CARET_SVG = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9.5 6.5L15 12l-5.5 5.5"/></svg>';
function railIcon(id) {
  const body = RAIL_ICON[id] || '<circle cx="12" cy="12" r="3"/>';
  return `<svg viewBox="0 0 24 24" aria-hidden="true">${body}</svg>`;
}

function renderRail() {
  const tree = $('#rail-tree');
  const q = S.railQuery.trim().toLowerCase();
  let html = `<div class="rail-search"><input id="rail-q" placeholder="${L(T('筛选分类…'), 'Filter…')}" value="${esc(S.railQuery)}"></div>`;
  html += `<div class="rail-label">${L(T('游戏库'), 'Library')}</div>`;
  for (const f of S.folders) {
    if (f.children) {
      if (q && !f.children.some((c) => (c.zh + c.en + c.id).toLowerCase().includes(q)) && !(f.zh + f.en).toLowerCase().includes(q)) continue;
      const open = S.folderOpen.has(f.id) || (q && f.children.some((c) => (c.zh + c.en + c.id).toLowerCase().includes(q)));
      html += `<div class="rail-group ${open ? 'open' : ''}" data-gid="${esc(f.id)}">`;
      html += `<button class="rail-item ${S.folder === f.id ? 'active' : ''}" data-toggle="${esc(f.id)}"><span class="ri-caret">${RAIL_CARET_SVG}</span><span class="ri-name">${esc(L(f.zh, f.en))}</span><span class="ri-count">${fmtNum(f.count)}</span></button>`;
      html += `<div class="rail-kids">`;
      let kids = f.children;
      if (q) kids = kids.filter((c) => (c.zh + c.en + c.id).toLowerCase().includes(q));
      const showAll = S.folderShowAll.has(f.id) || q;
      const limit = 40;
      const shown = showAll ? kids : kids.slice(0, limit);
      for (const c of shown) {
        html += `<button class="rail-item ${S.folder === c.id ? 'active' : ''}" data-folder="${esc(c.id)}" title="${esc(c.id)}"><span class="ri-name">${esc(L(c.zh, c.en))}</span><span class="ri-count">${fmtNum(c.count)}</span></button>`;
      }
      if (!showAll && kids.length > limit) {
        html += `<button class="rail-more" data-more="${esc(f.id)}">+ ${kids.length - limit} ${L(T('更多'), 'more')}</button>`;
      }
      html += `</div></div>`;
    } else {
      if (q && !(f.zh + f.en + f.id).toLowerCase().includes(q)) continue;
      html += `<button class="rail-item ${S.folder === f.id ? 'active' : ''}" data-folder="${esc(f.id)}"><span class="ri-ico">${railIcon(f.id)}</span><span class="ri-name">${esc(L(f.zh, f.en))}</span><span class="ri-count">${fmtNum(f.count)}</span></button>`;
    }
  }
  tree.innerHTML = html;
  renderCurFolder();
  const rq = $('#rail-q');
  if (rq) {
    rq.addEventListener('input', debounce((e) => { S.railQuery = e.target.value; renderRail(); const el = $('#rail-q'); if (el) { el.focus(); el.setSelectionRange(el.value.length, el.value.length); } }, 160));
  }
}

$('#rail-tree').addEventListener('click', (e) => {
  const t = e.target.closest('[data-folder],[data-toggle],[data-more]');
  if (!t) return;
  if (t.dataset.toggle) {
    const id = t.dataset.toggle;
    if (S.folderOpen.has(id)) S.folderOpen.delete(id); else S.folderOpen.add(id);
    // a group row is selectable too: the list (and the search) then covers every machine in
    // the group, and the current-category chip shows the group name
    if (S.folder !== id) setFolder(id); else renderRail();
    return;
  }
  if (t.dataset.more) { S.folderShowAll.add(t.dataset.more); renderRail(); return; }
  if (t.dataset.folder) {
    setFolder(t.dataset.folder);
  }
});

function syncQuickButtons() {
  const a = $('#btn-available'), f = $('#btn-fav');
  if (a) a.classList.toggle('active', S.folder === 'available');
  if (f) f.classList.toggle('active', S.folder === 'favorite');
}
function setFolder(id) {
  S.folder = id;
  syncQuickButtons();
  renderRail();
  reloadList();
  loadHero();
  // remember the choice so the next start restores it
  if (S.cfg && S.cfg.last_folder !== id) {
    S.cfg.last_folder = id;
    api('/api/last-folder', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ folder: id }) }).catch(() => {});
  }
}
function findFolder(id) {
  for (const f of S.folders) {
    if (f.id === id) return f;
    if (f.children) for (const c of f.children) if (c.id === id) return c;
  }
  return null;
}

// "当前分类" shown in the list bar (before the sort dropdown): the list and the search box
// only work inside the selected folder, which is invisible once the left rail is collapsed.
const FOLDER_FALLBACK = { all: T('全部游戏'), favorite: T('收藏夹'), available: T('可运行 (ROM 完整)'), unavailable: T('缺少 ROM') };
function folderPath(id) {
  for (const f of S.folders) {
    if (f.id === id) return [L(f.zh || f.id, f.en || f.id)];
    if (f.children) for (const c of f.children) if (c.id === id) return [L(f.zh || f.id, f.en || f.id), L(c.zh || c.id, c.en || c.id)];
  }
  return [FOLDER_FALLBACK[id] || id];
}
function renderCurFolder() {
  const el = $('#cur-folder');
  if (!el) return;
  const path = folderPath(S.folder);
  const text = path.join(' · ');
  el.innerHTML = `<span class="cf-k">${T('分类')}</span><span class="cf-v">${esc(text)}</span>`;
  el.classList.toggle('is-all', S.folder === 'all');
  const collapsed = $('#layout').classList.contains('rail-collapsed');
  el.title = collapsed ? `${T('当前分类：')}${text}${T('（点击展开左侧分类列表）')}` : `${T('当前分类：')}${text}`;
}

/* ---------------- filters chips ---------------- */
function activeFilterChips() {
  const chips = [];
  const f = S.filters;
  if (f.mt !== 15) {
    const names = [f.mt & 1 ? T('街机') : '', f.mt & 2 ? T('家用机') : '', f.mt & 4 ? T('系统') : '', f.mt & 8 ? T('设备') : ''].filter(Boolean);
    chips.push({ key: 'mt', text: T('类型：') + (names.join(' / ') || T('无')), reset: { mt: 15 }, warn: false });
  }
  if (f.rt !== 3) chips.push({ key: 'rt', text: f.rt === 1 ? T('仅可运行') : T('仅不可运行'), reset: { rt: 3 } });
  if (f.ds !== 7) {
    const n = [f.ds & 1 ? 'Good' : '', f.ds & 2 ? 'Imperfect' : '', f.ds & 4 ? 'Preliminary' : ''].filter(Boolean);
    chips.push({ key: 'ds', text: T('模拟：') + (n.join('/') || T('无')), reset: { ds: 7 } });
  }
  if (f.ct !== 3) chips.push({ key: 'ct', text: f.ct === 1 ? T('仅原版') : T('仅克隆'), reset: { ct: 3 } });
  if (f.me !== 3) chips.push({ key: 'me', text: f.me === 1 ? T('仅机械机台') : T('仅非机械'), reset: { me: 3 } });
  if (f.st !== 3) chips.push({ key: 'st', text: f.st === 1 ? T('仅含采样') : T('仅无采样'), reset: { st: 3 } });
  if (f.chd !== 3) chips.push({ key: 'chd', text: f.chd === 1 ? T('仅含 CHD') : T('仅无 CHD'), reset: { chd: 3 } });
  if (S.q.trim()) chips.push({ key: 'q', text: T('搜索：') + S.q.trim(), reset: { q: '' } });
  return chips;
}

function renderFilterChips() {
  const box = $('#filter-chips');
  const chips = activeFilterChips();
  let html = '';
  for (const c of chips) {
    html += `<span class="fchip ${c.warn ? 'warn' : ''}">${esc(c.text)}<button data-chip="${esc(c.key)}">×</button></span>`;
  }
  box.innerHTML = html;
  box.querySelectorAll('[data-chip]').forEach((b) => b.addEventListener('click', () => {
    const k = b.dataset.chip;
    if (k === 'q') { $('#search').value = ''; S.q = ''; $('#search').classList.remove('has-text'); }
    else if (k === 'mt') S.filters.mt = 15;
    else if (k === 'rt') S.filters.rt = 3;
    else if (k === 'ds') S.filters.ds = 7;
    else if (k === 'ct') S.filters.ct = 3;
    else if (k === 'me') S.filters.me = 3;
    else if (k === 'st') S.filters.st = 3;
    else if (k === 'chd') S.filters.chd = 3;
    renderFilterChips();
    reloadList();
    loadHero();
  }));
}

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

let listGen = 0;
let dataVer = 0;
let lastRenderKey = '';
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
  listGen++;
  resetRows();
  dataVer++;
  S.cache.clear();
  S.pending.clear();
  S.total = null;
  S.selIdx = null; // the old list position means nothing after a reload
  $('#list-wrap').scrollTop = 0;
  $('#list-items').innerHTML = '';
  $('#list-empty').classList.add('hidden');
  updateResultInfo();
  fetchChunk(0, listGen);
}

async function fetchChunk(ci, gen) {
  if (S.pending.has(ci)) return;
  S.pending.add(ci);
  const offset = ci * CHUNK;
  const limit = ci === 0 ? FIRST_BATCH : CHUNK;
  try {
    const data = await api('/api/games?' + listParams(offset, limit));
    if (gen !== listGen) return;
    S.total = data.total;
    if (data.rows && data.rows.length) dataVer++;
    (data.rows || []).forEach((row, i) => S.cache.set(offset + i, row));
    updateResultInfo();
    renderVisible();
    if (jumpFirstOnLoad) { jumpFirstOnLoad = false; selectFirstResult(); }
  } catch (e) {
    if (gen === listGen) toast(T('加载列表失败'), e.message, 'err');
  } finally {
    // the marker belongs to the generation that issued the request: a stale response must not
    // clear the marker of the request that replaced it
    if (gen === listGen) {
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
  return `<div class="row ${S.selected === r.n && !searchFocused() ? 'sel' : ''} ${r.c ? 'cloned' : ''}" data-i="${i}" data-name="${esc(r.n)}" style="top:${i * ROW_H}px">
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

let rafPending = false;
// incremental (keyed) virtual list state: rows/cards are created once and reused while scrolling,
// so scrolling never rebuilds the visible window (no flicker, no image re-requests).
let rowMap = new Map();   // list view: row index -> element
let gridMap = new Map();  // grid view: block index -> row element
let listMode = '';        // 'list' | 'grid'
let listColsSig = '';     // grid columns/card-width signature
let listTotal = -1;

function resetRows() {
  rowMap.clear(); gridMap.clear();
  listMode = ''; listColsSig = ''; listTotal = -1;
  lastRenderKey = '';
}

function htmlToEl(html) {
  const t = document.createElement('template');
  t.innerHTML = html.trim();
  return t.content.firstElementChild;
}

function renderVisible() {
  if (rafPending) return;
  rafPending = true;
  requestAnimationFrame(() => { rafPending = false; doRenderVisible(); });
}

function doRenderVisible() {
  const wrap = $('#list-wrap');
  const items = $('#list-items');
  if (S.total == null) return;
  const gen = listGen;
  if (S.total === 0) {
    items.innerHTML = ''; rowMap.clear(); gridMap.clear(); listMode = ''; items.style.height = '0px';
    updateResultInfo(); return;
  }
  if (listMode !== S.view || listTotal !== S.total) {
    items.innerHTML = ''; rowMap.clear(); gridMap.clear();
    listMode = S.view; listTotal = S.total; listColsSig = '';
  }
  const st = wrap.scrollTop;
  const vh = wrap.clientHeight || 600;

  if (S.view === 'list') {
    if (items.className !== 'list-items') items.className = 'list-items';
    const hpx = (S.total * ROW_H) + 'px';
    if (items.style.height !== hpx) items.style.height = hpx;
    const start = Math.max(0, Math.floor(st / ROW_H) - 2);
    const end = Math.min(S.total, Math.ceil((st + vh) / ROW_H) + 4);
    ensureChunks(start, Math.min(S.total, end + 120), gen); // prefetch a couple of screens ahead
    trimCache(Math.floor((st + vh / 2) / ROW_H));
    for (const [i, el] of rowMap) { if (i < start || i >= end) { el.remove(); rowMap.delete(i); } }
    for (let i = start; i < end; i++) {
      const r = S.cache.get(i);
      let el = rowMap.get(i);
      if (el && el._skel && r) {
        const n = htmlToEl(rowHtml(i, r));
        el.replaceWith(n); rowMap.set(i, n); continue;
      }
      if (el) continue;
      el = r ? htmlToEl(rowHtml(i, r)) : htmlToEl(`<div class="row skeleton" style="top:${i * ROW_H}px;opacity:.35"></div>`);
      if (!r) el._skel = true;
      items.appendChild(el);
      rowMap.set(i, el);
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
    if (listColsSig !== colsSig) { items.innerHTML = ''; gridMap.clear(); listColsSig = colsSig; }
    for (const [b, el] of gridMap) { if (b < b0 || b >= b1) { el.remove(); gridMap.delete(b); } }
    let ref = null;
    for (let b = b0; b < b1; b++) {
      let sig = '';
      for (let k = 0; k < cols; k++) {
        const i = b * cols + k;
        if (i >= S.total) break;
        sig += S.cache.has(i) ? '1' : '0';
      }
      let el = gridMap.get(b);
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
        if (el) { el.replaceWith(n); gridMap.set(b, n); el = n; } else { el = n; gridMap.set(b, el); }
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

/* ---------------- selection / detail ---------------- */
let selectSeq = 0;
async function selectMachine(name) {
  if (!name) return;
  S.selected = name;
  S.detail = null;
  S.infoTexts = null;
  S.artKinds = null;
  S.detailTab = 'art';
  const seq = ++selectSeq;
  syncSelection();
  $('#detail-empty').classList.add('hidden');
  $('#detail-inner').classList.remove('hidden');
  $('#detail-inner').innerHTML = `<div style="padding:30px;display:flex;flex-direction:column;gap:12px"><div class="skeleton" style="height:150px"></div><div class="skeleton" style="height:24px;width:70%"></div><div class="skeleton" style="height:16px;width:45%"></div><div class="skeleton" style="height:90px"></div></div>`;
  try {
    const [d, info, art] = await Promise.all([
      api('/api/game/' + encodeURIComponent(name)),
      api('/api/game/' + encodeURIComponent(name) + '/info').catch(() => ({})),
      api('/api/game/' + encodeURIComponent(name) + '/art').catch(() => ({ kinds: [] })),
    ]);
    if (seq !== selectSeq) return;
    S.detail = d;
    S.infoTexts = info || {};
    S.artKinds = art.kinds || [];
    renderDetail();
  } catch (e) {
    if (seq !== selectSeq) return;
    $('#detail-inner').innerHTML = `<div style="padding:24px;color:var(--txt-2)">${T('加载失败：')}${esc(e.message)}</div>`;
  }
}

const DRIVER_NAMES = ['Good', 'Imperfect', 'Preliminary'];
const MTYPE_NAMES = [T('街机'), T('家用机'), T('系统'), T('设备')];

function statusChip(ds) {
  if (ds === 0) return '<span class="meta-chip ok">● Good</span>';
  if (ds === 1) return '<span class="meta-chip warn">● Imperfect</span>';
  return '<span class="meta-chip bad">● Preliminary</span>';
}

function renderDetail() {
  const d = S.detail;
  if (!d) return;
  const a = d.audit || {};
  const loc = d.localized || '';
  const title = loc || d.description || d.name;
  const sub = loc ? (d.description || '') : '';
  const fav = d.favorite ? 'on' : '';
  const romsOk = a.audited && a.roms_bad === 0 && (a.roms_good === a.roms_total);
  const romCls = !a.audited ? '' : (romsOk ? 'ok' : (a.roms_bad > 0 ? 'bad' : 'warn'));
  const disp = (d.displays && d.displays[0]) || null;

  let html = `
  <div class="d-hero">
    <img src="/api/art/title/${encodeURIComponent(d.name)}" onerror="this.onerror=null;this.src='/api/art/snap/${encodeURIComponent(d.name)}';this.onerror=function(){this.style.display='none'}">
    <div class="d-scrim"></div>
    <button class="d-fav ${fav}" id="d-fav" title="${T('收藏 / 取消收藏')}">★</button>
    <button class="d-close" id="d-close" title="${T('关闭')}">×</button>
  </div>
  <div class="d-head">
    <div class="d-title">${esc(title)}</div>
    ${sub ? `<div class="d-sub">${esc(sub)}</div>` : ''}
    <div class="d-meta">
      ${statusChip(d.drv_status)}
      <span class="meta-chip"><b>${esc(d.year || '----')}</b></span>
      <span class="meta-chip">${esc(d.manufacturer || T('未知厂商'))}</span>
      <span class="meta-chip accent">${MTYPE_NAMES[d.mtype] ?? '—'}</span>
      ${a.available ? `<span class="meta-chip ok">${T('✓ 可运行')}</span>` : `<span class="meta-chip bad">${T('✕ ROM 不完整')}</span>`}
      ${d.savestate >= 1 ? `<span class="meta-chip">${T('存档 ✓')}</span>` : ''}
    </div>
  </div>
  <div class="d-actions">
    <button class="btn primary" id="d-play"><svg viewBox="0 0 24 24"><path d="M8 5v14l11-7z"/></svg>${L(T('开始游戏'), 'Play')}</button>
    <button class="btn ghost icon-only" id="d-adv" title="${T('高级启动（存档/录像/参数）')}">⚙</button>
    <button class="btn ghost icon-only" id="d-ips" title="${T('IPS 补丁')}">✦</button>
    <div class="hero-rate d-rate" id="d-rate" title="${T('好玩度（-10 ~ 10，默认 0）：大拇指朝上 +1，朝下 -1；越高，随机精选越容易抽到它；越低越难抽到，可以为负数')}">
      <span class="rate-label">${T('好玩度')}</span>
      <button class="rate-btn down" id="d-rate-down" title="${T('不好玩（好玩度 -1，随机到的概率降低）')}"><svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor" aria-hidden="true"><path d="M15 3H6c-.83 0-1.54.5-1.84 1.22l-3.02 7.05c-.09.23-.14.47-.14.73v2c0 1.1.9 2 2 2h6.31l-.95 4.57-.03.32c0 .41.17.79.44 1.06L9.83 23l6.59-6.59c.36-.36.58-.86.58-1.41V5c0-1.1-.9-2-2-2zm4 0v12h4V3h-4z"/></svg></button>
      <b class="rate-score" id="d-rate-score">0</b>
      <button class="rate-btn up" id="d-rate-up" title="${T('好玩（好玩度 +1，随机到的概率提高）')}"><svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor" aria-hidden="true"><path d="M2 20h2c.55 0 1-.45 1-1v-9c0-.55-.45-1-1-1H2v11zm19.83-7.12c.11-.25.17-.52.17-.8V11c0-1.1-.9-2-2-2h-5.5l.92-4.65c.05-.22.02-.46-.08-.66-.23-.45-.52-.86-.88-1.22L14 2 7.59 8.41C7.21 8.79 7 9.3 7 9.83v7.84C7 18.95 8.05 20 9.34 20h8.11c.7 0 1.36-.37 1.72-.97l2.66-6.15z"/></svg></button>
    </div>
  </div>
  <div class="d-tabs">
    ${tabBtn('art', T('图集'))}${tabBtn('overview', T('概览'))}${tabBtn('info', T('资料'))}${tabBtn('roms', 'ROM')}${tabBtn('details', T('详情'))}
  </div>
  <div class="d-body" id="d-body"></div>`;

  $('#detail-inner').innerHTML = html;
  $('#d-close').addEventListener('click', () => { S.selected = null; $('#detail-empty').classList.remove('hidden'); $('#detail-inner').classList.add('hidden'); syncSelection(); });
  $('#d-fav').addEventListener('click', toggleFavorite);
  $('#d-play').addEventListener('click', () => runMachine(d.name));
  $('#d-adv').addEventListener('click', () => openRunAdvance(d.name));
  $('#d-ips').addEventListener('click', () => openIps(d.name));
  showDetailRating(d.score ?? 0);
  $('#d-rate-down').addEventListener('click', () => rateDetail(-1));
  $('#d-rate-up').addEventListener('click', () => rateDetail(1));
  $$('.d-tab', $('#detail-inner')).forEach((b) => b.addEventListener('click', () => { S.detailTab = b.dataset.tab; $$('.d-tab', $('#detail-inner')).forEach((x) => x.classList.toggle('active', x === b)); renderDetailBody(); }));
  renderDetailBody();
}

function tabBtn(id, label) {
  return `<button class="d-tab ${S.detailTab === id ? 'active' : ''}" data-tab="${id}">${label}</button>`;
}

function renderDetailBody() {
  const d = S.detail;
  const body = $('#d-body');
  if (!d || !body) return;
  const a = d.audit || {};
  const tab = S.detailTab;
  if (tab === 'overview') {
    const disp = (d.displays && d.displays[0]) || null;
    const info = S.infoTexts || {};
    const history = info.history || '';
    const mi = info.mameinfo || '';
    let html = `<div class="tiles">
      <div class="tile ${a.available ? 'ok' : 'bad'}"><div class="k">${T('ROM 状态')}</div><div class="v">${a.roms_good}/${a.roms_total} <small>${a.roms_bad ? T('· 坏 ') + a.roms_bad : ''}${a.audited ? '' : T('· 未校验')}</small></div></div>
      <div class="tile ${a.chds_total ? (a.chds_good >= a.chds_total ? 'ok' : 'warn') : ''}"><div class="k">${T('CHD 硬盘')}</div><div class="v">${a.chds_total ? `${a.chds_good}/${a.chds_total}` : '—'} <small>${a.chds_total ? '' : T('无')}</small></div></div>
      <div class="tile"><div class="k">${T('玩家 / 声道')}</div><div class="v">${d.players || '—'}P <small>· ${d.channels || 0} ch</small></div></div>
      <div class="tile"><div class="k">${T('显示')}</div><div class="v">${disp ? `${disp.width}×${disp.height}` : '—'} <small>${disp && disp.refresh ? '@ ' + Number(disp.refresh).toFixed(2) + 'Hz' : ''}</small></div></div>
      <div class="tile ${d.drv_status === 0 ? 'ok' : d.drv_status === 1 ? 'warn' : 'bad'}"><div class="k">${T('驱动状态')}</div><div class="v">${DRIVER_NAMES[d.drv_status] ?? '—'}</div></div>
      <div class="tile"><div class="k">${T('采样音效')}</div><div class="v">${d.has_sample ? (a.samples_ok ? T('✓ 已就绪') : T('✕ 缺失')) : '—'}</div></div>
    </div>`;
    if (d.features && d.features.length) {
      html += `<div class="sec-title">${T('特性')}</div><div class="tag-list">${d.features.map((f) => `<span class="tag">${esc(f[0])}: ${esc(f[1])}</span>`).join('')}</div>`;
    }
    if (d.softwarelists && d.softwarelists.length) {
      html += `<div class="sec-title">${T('软件列表')}</div><div class="tag-list">${d.softwarelists.map((s) => `<span class="tag">${esc(s.name)}${s.status ? ' · ' + esc(s.status) : ''}</span>`).join('')}</div>`;
    }
    if (history) {
      html += `<div class="sec-title">${T('游戏历史 (Arcade History)')}</div><div class="info-text" id="ov-history" style="max-height:260px;overflow:auto">${esc(history.slice(0, 4000))}${history.length > 4000 ? '\n…' : ''}</div>`;
      if (history.length > 4000) html += `<button class="btn ghost" id="ov-more" style="margin-top:8px;height:30px;font-size:12px">${T('展开全部')}</button>`;
    } else if (mi) {
      html += `<div class="sec-title">${T('MAME 信息')}</div><div class="info-text" style="max-height:260px;overflow:auto">${esc(mi.slice(0, 4000))}</div>`;
    }
    if (d.cloneof) html += `<div class="sec-title">${T('克隆关系')}</div><div class="kv"><div class="k">${T('原版')}</div><div class="v"><a href="#" data-goto="${esc(d.cloneof)}">${esc(d.cloneof)}</a></div>${d.romof ? `<div class="k">${T('ROM 来源')}</div><div class="v">${esc(d.romof)}</div>` : ''}${d.sampleof ? `<div class="k">${T('采样来源')}</div><div class="v">${esc(d.sampleof)}</div>` : ''}</div>`;
    body.innerHTML = html;
    const more = $('#ov-more', body);
    if (more) more.addEventListener('click', () => { $('#ov-history', body).textContent = history; more.remove(); });
    body.querySelectorAll('[data-goto]').forEach((x) => x.addEventListener('click', (e) => { e.preventDefault(); selectMachine(x.dataset.goto); }));
    return;
  }

  if (tab === 'info') {
    const info = S.infoTexts || {};
    const order = [['history', T('游戏历史 History')], ['mameinfo', T('MAME 信息 MAMEINFO')], ['command', T('出招表 Command')], ['gameinit', T('初始化设置 GameInit')], ['story', T('故事 Story')], ['sysinfo', T('系统信息 Sysinfo')], ['scores', T('高分榜 MARP Scores')]];
    let html = '';
    let any = false;
    for (const [k, label] of order) {
      const t = info[k];
      if (!t) continue;
      any = true;
      html += `<details class="info-block" ${!document.querySelector('details[data-auto]') ? 'open data-auto="1"' : ''}><summary>${label}</summary><div class="info-text">${esc(t)}</div></details>`;
    }
    if (!any) html = `<div class="muted">${T('暂无该机台的资料文本（history.xml / mameinfo.dat / command.dat 等未收录）。')}</div>`;
    body.innerHTML = html;
    return;
  }

  if (tab === 'roms') {
    const roms = d.roms || [];
    const disks = d.disks || [];
    const samples = d.samples || [];
    const ST = [
      ['✅', 'st-good', T('good：校验通过')],
      [T('坏转储'), 'st-bad', T('baddump：转储数据有误')],
      [T('无转储'), 'st-nodump', T('nodump：该 ROM 尚未被转储')],
    ];
    const stTag = (s) => {
      const [t, c, tip] = ST[s === 0 ? 0 : s === 1 ? 1 : 2];
      return `<span class="${c}" title="${tip}">${t}</span>`;
    };
    let html = `<div class="sec-title">ROM (${roms.length})</div>`;
    if (roms.length) {
      html += `<div class="rom-list">`;
      for (const r of roms) {
        let tags = '';
        if (r.merge) {
          tags += r.merge !== r.name
            ? `<span class="rom-tag" title="${T('该文件取自父集 ROM：')}${esc(r.merge)}">${T('← 父集')} ${esc(r.merge)}</span>`
            : `<span class="rom-tag" title="${T('该文件与父集同名，直接使用父集里的')}">${T('父集')}</span>`;
        }
        if (r.optional) tags += `<span class="rom-tag" title="${T('可选 ROM：缺少也能运行')}">${T('可选')}</span>`;
        html += `<div class="rom-row"><div class="rom-l1"><span class="rom-file">${esc(r.name)}</span>${tags}<span class="rom-size">${fmtSize(r.size)}</span></div><div class="rom-l2"><span class="rom-crc">${esc((r.crc || 0).toString(16).padStart(8, '0'))}</span><span class="rom-region">${esc(r.region || '')}</span>${stTag(r.status)}</div></div>`;
      }
      html += `</div>`;
      html += `<div class="rom-legend"><span class="st-good">✅</span> = ${T('校验通过')} · ${T('父集')} = ${T('取自父集的同名文件（合并集不重复存放）')} · ${T('可选')} = ${T('缺少也能运行')} · ${T('坏转储 / 无转储')} = ${T('原始转储有问题或缺失')}</div>`;
    } else html += `<div class="muted">${T('无机台 ROM（可能为设备或软件列表机台）。')}</div>`;
    if (disks.length) {
      html += `<div class="sec-title">${T('硬盘 CHD (')}${disks.length})</div><div class="rom-list">`;
      for (const k of disks) html += `<div class="rom-row"><div class="rom-l1"><span class="rom-file">${esc(k.name)}</span></div><div class="rom-l2"><span class="rom-region">${esc(k.region || '')}</span>${stTag(k.status)}</div></div>`;
      html += `</div>`;
    }
    if (samples.length) {
      html += `<div class="sec-title">${T('采样音效 (')}${samples.length})</div><div class="tag-list">${samples.map((s) => `<span class="tag">${esc(s)}</span>`).join('')}</div>`;
    }
    body.innerHTML = html;
    return;
  }

  if (tab === 'art') {
    const kinds = S.artKinds || [];
    if (!kinds.length) { body.innerHTML = `<div class="muted">${T('该机台暂无图片资源（snap / title / flyer / cabinet 等目录或 zip 中未找到）。')}</div>`; return; }
    const KIND_LABEL = { snap: T('游戏截图 Snap'), title: T('标题画面 Title'), flyer: T('宣传单 Flyer'), cabinet: T('街机框体 Cabinet'), marquee: T('灯箱 Marquee'), cpanel: T('控制面板 CPanel'), pcb: T('电路板 PCB'), cover: T('封面 Cover'), end: T('结局 End'), boss: 'Boss', logo: 'Logo', score: T('高分 Score'), versus: T('对战 Versus'), gameover: 'GameOver', select: T('选人 Select'), artpreview: T('艺术预览 Artwork'), howto: T('操作说明 HowTo'), icon: T('图标 Icon') };
    let html = '<div class="art-grid">';
    for (const k of kinds) {
      const n = Math.min(k.count || 1, 4);
      for (let i = 0; i < n; i++) {
        const url = `/api/art/${k.kind}/${encodeURIComponent(d.name)}/${i}`;
        html += `<div class="art-thumb" data-full="${url}"><img loading="lazy" src="${url}"><span>${esc(KIND_LABEL[k.kind] || k.kind)}${n > 1 ? ' #' + (i + 1) : ''}</span></div>`;
      }
    }
    html += '</div>';
    body.innerHTML = html;
    body.querySelectorAll('.art-thumb').forEach((t) => t.addEventListener('click', () => openLightbox(t.dataset.full)));
    return;
  }

  if (tab === 'details') {
    const chips = (d.chips || []).map((c) => `<span class="tag">${c.kind === 0 ? 'CPU' : 'Audio'}: ${esc(c.name)}${c.clock ? ' @ ' + (c.clock / 1e6).toFixed(4) + ' MHz' : ''}</span>`).join('');
    const ctrls = (d.controls || []).map((c) => `<span class="tag">P${c.player} ${esc(c.ctype)}${c.buttons ? ' ×' + c.buttons : ''}</span>`).join('');
    const disps = (d.displays || []).map((x) => `<span class="tag">${esc(x.dtype)} ${x.width}×${x.height} @${Number(x.refresh || 0).toFixed(2)}Hz rot ${x.rotate}</span>`).join('');
    const devs = (d.devices || []).map((x) => `<span class="tag">${esc(x)}</span>`).join('');
    const slots = (d.slots || []).map((x) => `<span class="tag">${esc(x)}</span>`).join('');
    const html = `<div class="kv">
      <div class="k">${T('ROM 名')}</div><div class="v mono">${esc(d.name)}</div>
      <div class="k">${T('英文名')}</div><div class="v">${esc(d.description || '')}</div>
      <div class="k">${T('中文名')}</div><div class="v">${esc(d.localized || '—')}</div>
      <div class="k">${T('年份')}</div><div class="v">${esc(d.year || '—')}</div>
      <div class="k">${T('厂商')}</div><div class="v">${esc(d.manufacturer || '—')}</div>
      <div class="k">${T('驱动源文件')}</div><div class="v mono">${esc(d.sourcefile || '—')}</div>
      <div class="k">${T('原版')}</div><div class="v mono">${esc(d.cloneof || '—')}</div>
      <div class="k">${T('ROM 来源')}</div><div class="v mono">${esc(d.romof || '—')}</div>
      <div class="k">${T('采样来源')}</div><div class="v mono">${esc(d.sampleof || '—')}</div>
      <div class="k">${T('标记')}</div><div class="v">${d.isbios ? 'BIOS ' : ''}${d.isdevice ? 'Device ' : ''}${d.ismechanical ? 'Mechanical ' : ''}${d.runnable ? 'Runnable' : 'UnRunnable'}</div>
      <div class="k">${T('控制')}</div><div class="v"><div class="tag-list">${ctrls || '—'}</div></div>
      <div class="k">${T('显示')}</div><div class="v"><div class="tag-list">${disps || '—'}</div></div>
      <div class="k">${T('芯片')}</div><div class="v"><div class="tag-list">${chips || '—'}</div></div>
      <div class="k">${T('设备')}</div><div class="v"><div class="tag-list">${devs || '—'}</div></div>
      <div class="k">${T('插槽')}</div><div class="v"><div class="tag-list">${slots || '—'}</div></div>
    </div>`;
    body.innerHTML = html;
    return;
  }
}

async function toggleFavorite() {
  const d = S.detail;
  if (!d) return;
  await toggleFav(d.name);
}

// star on a list row / grid card (and the detail button): lit = favourited
async function toggleFav(name) {
  if (!name) return;
  const add = !S.favSet.has(name);
  try {
    await api('/api/favorite', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name, add }) });
    if (add) S.favSet.add(name); else S.favSet.delete(name);
    if (S.detail && S.detail.name === name) {
      S.detail.favorite = add;
      const btn = $('#d-fav');
      if (btn) btn.classList.toggle('on', add);
    }
    syncFavStar(name);
    toast(add ? T('已加入收藏') : T('已取消收藏'), name, 'ok');
    loadFolders();
    if (S.folder === 'favorite' && !add) reloadList();
  } catch (e) { toast(T('收藏失败'), e.message, 'err'); }
}

/* ---------------- lightbox ---------------- */
function openLightbox(url) {
  $('#lightbox-img').src = url;
  $('#lightbox').classList.remove('hidden');
}
$('#lightbox-close').addEventListener('click', () => $('#lightbox').classList.add('hidden'));
$('#lightbox').addEventListener('click', (e) => { if (e.target.id === 'lightbox') $('#lightbox').classList.add('hidden'); });

/* ---------------- run ---------------- */
async function runMachine(name, opts = {}) {
  try {
    const r = await api('/api/run', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name, opts }) });
    toast(T('已启动 ') + name, (r.args || []).join(' '), 'ok');
    pollState();
  } catch (e) {
    toast(T('启动失败'), e.message, 'err');
  }
}

$('#btn-stop').addEventListener('click', async () => {
  try { await api('/api/stop', { method: 'POST' }); toast(T('已请求停止'), '', 'ok'); } catch (e) { toast(T('停止失败'), e.message, 'err'); }
});

function openRunAdvance(name) {
  const rd = (S.cfg && S.cfg.run_defaults) || {};
  const row = (id, label, type = 'text', val = '') => `<div class="form-row"><div class="fl">${label}</div><input id="${id}" type="${type}" value="${esc(val)}"></div>`;
  const sw = (id, label, on) => `<div class="form-row"><div class="fl">${label}</div><label class="switch"><input type="checkbox" id="${id}" ${on ? 'checked' : ''}><i></i></label></div>`;
  const html = `
  <div class="modal-head"><h3>${T('高级启动 ·')} <span class="mono" style="color:var(--accent)">${esc(name)}</span></h3><button class="icon-btn sm" onclick="closeModal()">×</button></div>
  <div class="modal-body">
    ${row('ra-state', T('存档状态 -state'), 'text', rd.state || '')}
    ${sw('ra-autosave', T('自动存档 -autosave'), rd.autosave)}
    ${sw('ra-record', T('录制输入 -record'), rd.record)}
    ${sw('ra-playback', T('回放输入 -playback'), rd.playback)}
    ${row('ra-input', T('输入目录 -input_directory'), 'text', rd.input_dir || '')}
    ${row('ra-snap', T('截图目录 -snapshot_directory'), 'text', rd.snapshot_dir || '')}
    ${row('ra-nvram', T('NVRAM 目录 -nvram_directory'), 'text', rd.nvram_dir || '')}
    ${sw('ra-mng', T('录制 MNG -mngwrite'), rd.mngwrite)}
    ${sw('ra-avi', T('录制 AVI -aviwrite'), rd.aviwrite)}
    ${sw('ra-wav', T('录制 WAV -wavwrite'), rd.wavwrite)}
    ${row('ra-software', T('软件列表项（可选，如 nes 的卡带名）'), 'text', '')}
    ${row('ra-extra', T('附加参数'), 'text', rd.extra || '')}
  </div>
  <div class="modal-foot"><button class="btn ghost" onclick="closeModal()">${T('取消')}</button><button class="btn primary" id="ra-go">${T('启动')}</button></div>`;
  const m = openModal(html);
  m.querySelector('#ra-go').addEventListener('click', () => {
    const opts = {
      state: m.querySelector('#ra-state').value.trim() || null,
      autosave: m.querySelector('#ra-autosave').checked,
      record: m.querySelector('#ra-record').checked,
      playback: m.querySelector('#ra-playback').checked,
      input_dir: m.querySelector('#ra-input').value.trim() || null,
      snapshot_dir: m.querySelector('#ra-snap').value.trim() || null,
      nvram_dir: m.querySelector('#ra-nvram').value.trim() || null,
      mngwrite: m.querySelector('#ra-mng').checked,
      aviwrite: m.querySelector('#ra-avi').checked,
      wavwrite: m.querySelector('#ra-wav').checked,
      software: m.querySelector('#ra-software').value.trim() || null,
      extra: m.querySelector('#ra-extra').value.trim() || null,
    };
    closeModal();
    runMachine(name, opts);
  });
}

/* ---------------- IPS ---------------- */
async function openIps(name) {
  let data = { patches: [] };
  try { data = await api('/api/ips/' + encodeURIComponent(name)); } catch {}
  const patches = data.patches || [];
  const list = patches.length
    ? patches.map((p) => `<div class="form-row"><div class="fl">${esc(p.title || p.file)}<small>${esc(p.file)}${p.crc ? ' · crc ' + esc(p.crc) : ''}</small></div></div>`).join('')
    : `<div class="muted">${T('在 {a} 或 {b} 中没有找到补丁文件。', { a: `<span class="mono">ips/${esc(name)}/*.ips</span>`, b: `<span class="mono">ips/${esc(name)}.dat</span>` })}</div>`;
  const html = `
  <div class="modal-head"><h3>${T('IPS 补丁 ·')} <span class="mono" style="color:var(--accent)">${esc(name)}</span></h3><button class="icon-btn sm" onclick="closeModal()">×</button></div>
  <div class="modal-body">${list}
    <div class="muted" style="margin-top:10px">${T('应用补丁会生成')} <span class="mono">ipscache/roms/${esc(name)}.zip</span>${T('，下次启动该游戏时自动以补丁版 ROM 运行（')}<span class="mono">-rompath</span> ${T('前置）。')}</div>
  </div>
  <div class="modal-foot"><button class="btn ghost" onclick="closeModal()">${T('关闭')}</button><button class="btn primary" id="ips-apply" ${patches.length ? '' : 'disabled'}>${T('应用补丁')}</button></div>`;
  const m = openModal(html);
  m.querySelector('#ips-apply').addEventListener('click', async () => {
    const btn = m.querySelector('#ips-apply');
    btn.disabled = true; btn.innerHTML = `<span class="spinner"></span> ${T('应用中…')}`;
    try {
      const r = await api('/api/ips/apply', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name }) });
      toast(T('IPS 补丁已应用'), `${T('应用')} ${r.applied} ${T('个补丁，写入')} ${r.written} ${T('个 ROM →')} ${r.zip}`, 'ok');
      closeModal();
    } catch (e) { toast(T('应用失败'), e.message, 'err'); btn.disabled = false; btn.textContent = T('应用补丁'); }
  });
}

/* ---------------- settings ---------------- */
$('#btn-settings').addEventListener('click', () => openSettings());
function pathStatusText() {
  const i = S.info || {};
  if (!i.mame_exe_exists) return `${T('未找到 mame.exe：')}${i.mame_exe || ''}`;
  return `MAME ${i.build || '?'} · ${fmtNum(i.machine_count)} ${T('台 · 校验')} ${i.audit_at ? new Date(i.audit_at * 1000).toLocaleString() : T('未校验')}${i.audit_summary ? T(' · 可运行 ') + fmtNum(i.audit_summary.available) + T(' 台') : ''}`;
}
async function openSettings(tab = 'general') {
  const cfg = S.cfg || {};
  const html = `
  <div class="modal-head"><h3>${T('设置')}</h3><button class="icon-btn sm" onclick="closeModal()">×</button></div>
  <div class="modal-tabs">
    <button class="modal-tab" data-st="general">${T('常规')}</button>
    <button class="modal-tab" data-st="paths">${T('路径')}</button>
    <button class="modal-tab" data-st="ini">${T('MAME 选项')}</button>
    <button class="modal-tab" data-st="appearance">${T('外观')}</button>
    <button class="modal-tab" data-st="about">${T('关于')}</button>
  </div>
  <div class="modal-body" id="set-body"></div>
  <div class="modal-foot"><button class="btn ghost" onclick="closeModal()">${T('关闭')}</button><button class="btn primary" id="set-save">${T('保存设置')}</button></div>`;
  const m = openModal(html, { wide: true, cls: 'set-modal', onClose: () => { if (S.cfg) applyTheme(S.cfg.theme || 'aurora'); clearIniDraft(); } });
  let curTab = tab;
  const body = m.querySelector('#set-body');
  // edits live in a draft so switching tabs never drops unsaved changes
  const draft = JSON.parse(JSON.stringify(cfg));
  draft.view = S.view || draft.view || 'list'; // the live view wins over the polled snapshot
  draft.icon_size = iconSize;
  const harvest = () => {
    const g = (id) => body.querySelector(id);
    if (g('#st-view')) draft.view = g('#st-view').value;
    if (g('#st-lang')) draft.lang = g('#st-lang').value;
    if (g('#st-hide')) draft.hide_console = g('#st-hide').checked;
    if (g('#st-audit')) draft.auto_audit = g('#st-audit').checked;
    if (g('#st-extra')) draft.extra_args = g('#st-extra').value;
    if (g('#st-nameslist')) draft.names_list = g('#st-nameslist').value.trim();
    if (g('#st-theme')) draft.theme = g('#st-theme').value;
    if (g('#st-iconsize')) draft.icon_size = clampIconSize(g('#st-iconsize').value);
    if (g('#st-mamedir')) draft.mame_dir = g('#st-mamedir').value.trim();
    if (g('#st-mameexe')) draft.mame_exe = g('#st-mameexe').value.trim() || 'mame.exe';
  };
  const renderTab = async () => {
    m.querySelectorAll('.modal-tab').forEach((b) => b.classList.toggle('active', b.dataset.st === curTab));
    // the save button always reads 保存设置 (no per-tab renaming: it confused people)
    m.querySelector('#set-save').style.display = curTab === 'about' ? 'none' : '';
    if (curTab === 'general') {
      body.innerHTML = `
      <div class="form-row"><div class="fl">${T('语言')}<small>${T('界面语言，保存后立即生效')}</small></div><select id="st-lang"><option value="zh">中文</option><option value="en">English</option></select></div>
      <div class="form-row"><div class="fl">${T('游戏名称列表')}<small>${T('游戏名称列表文件（如 mame_cn.lst）')}</small></div><div class="ctl-path"><input id="st-nameslist" type="text" value="${esc(draft.names_list || '')}" placeholder="${T('默认（不启用）')}"><button type="button" class="path-browse" id="st-nameslist-browse">${T('浏览')}</button><button type="button" class="path-browse" id="st-nameslist-clear">${T('清除')}</button></div></div>
      <div class="form-row"><div class="fl">${T('视图')}<small>${T('列表显示 / 封面网格，与顶栏切换同步')}</small></div><select id="st-view"><option value="list">${T('列表')}</option><option value="grid">${T('封面网格')}</option></select></div>
      <div class="form-row"><div class="fl">${T('隐藏 MAME 控制台窗口')}</div><label class="switch"><input type="checkbox" id="st-hide"><i></i></label></div>
      <div class="form-row"><div class="fl">${T('启动后自动校验 ROM')}<small>${T('扫描 rompath 下 zip 并校验 CRC')}</small></div><label class="switch"><input type="checkbox" id="st-audit"><i></i></label></div>
      <div class="form-row"><div class="fl">${T('MAME 附加参数')}<small>${T('每次启动都会附加，如 -skip_gameinfo -nothrottle')}</small></div><input id="st-extra" type="text" value="${esc(draft.extra_args || '')}"></div>`;
        body.querySelector('#st-view').value = draft.view || 'list';
        body.querySelector('#st-lang').value = draft.lang === 'en' ? 'en' : 'zh';
      body.querySelector('#st-hide').checked = draft.hide_console !== false;
      body.querySelector('#st-audit').checked = draft.auto_audit !== false;
      body.querySelector('#st-nameslist-browse').addEventListener('click', () => openFilePicker(body.querySelector('#st-nameslist')));
      body.querySelector('#st-nameslist-clear').addEventListener('click', () => {
        const i = body.querySelector('#st-nameslist');
        i.value = '';
        i.dispatchEvent(new Event('input', { bubbles: true }));
      });
    } else if (curTab === 'paths') {
      body.innerHTML = `
      <div class="form-row"><div class="fl">${T('MAME 目录')}<small>${T('包含 mame.exe / mame.ini / roms / dats 的目录')}</small></div><div class="ctl-path"><svg class="path-ico" viewBox="0 0 16 16"><path d="M1.8 4.2c0-.6.5-1.1 1.1-1.1h3l1.4 1.5h5.8c.6 0 1.1.5 1.1 1.1v6.1c0 .6-.5 1.1-1.1 1.1H2.9c-.6 0-1.1-.5-1.1-1.1z"/></svg><input id="st-mamedir" type="text" value="${esc(draft.mame_dir || '')}"><button type="button" class="path-browse" id="st-mamedir-browse" title="${T('浏览文件夹…')}">${T('浏览')}</button></div></div>
      <div class="form-row"><div class="fl">${T('MAME 可执行文件')}<small>${T('相对 MAME 目录或绝对路径')}</small></div><input id="st-mameexe" type="text" value="${esc(draft.mame_exe || 'mame.exe')}"></div>
      <div class="form-row"><div class="fl">${T('本机状态')}<small${S.info && !S.info.mame_exe_exists ? ' style="color:var(--bad)"' : ''}>${esc(pathStatusText())}</small></div><div></div></div>
      <div class="muted" style="margin-top:8px">${T('数据文件：SQLite 位于')} <span class="mono">${esc(S.info ? S.info.config_dir : '')}</span>${T('。修改 MAME 目录后保存会重建机台索引并重新校验 ROM。')}</div>`;
      body.querySelector('#st-mamedir-browse').addEventListener('click', () => openDirPicker(body.querySelector('#st-mamedir')));
    } else if (curTab === 'appearance') {
      body.innerHTML = `
      <div class="form-row"><div class="fl">${T('主题')}</div><select id="st-theme"><option value="aurora">${T('极光 Aurora（默认）')}</option><option value="ember">${T('熔岩 Ember')}</option><option value="matrix">${T('矩阵 Matrix')}</option></select></div>
      <div class="form-row"><div class="fl">${T('列表图标大小')}<small>${ICON_MIN}–${ICON_MAX} ${T('px，列表行高随图标变化')}</small></div><input id="st-iconsize" type="number" min="${ICON_MIN}" max="${ICON_MAX}" step="1" value="${draft.icon_size || ICON_DEFAULT}"></div>
      <div class="muted" style="margin-top:8px">${T('主题会立即应用到界面。')}</div>`;
      body.querySelector('#st-theme').value = draft.theme || 'aurora';
      body.querySelector('#st-theme').addEventListener('change', (e) => applyTheme(e.target.value));
    } else if (curTab === 'ini') {
      closeCSelect();
      await renderIniTab(body);
    } else if (curTab === 'about') {
      closeCSelect();
      const ver = (S.info && S.info.version) || '';
      body.innerHTML = `
      <div class="about-card">
        <div class="about-brand">
          <span class="about-logo">M</span>
          <div><div class="about-name">MXUI·RS</div><div class="about-sub">${T('MAME 的 GUI 外壳 · Rust 后端 + WebView2 界面')}</div></div>
        </div>
        <div class="about-rows">
          <div class="about-row"><span>${T('版本')}</span><span class="about-ver"><b class="mono">v${esc(ver)}</b><button type="button" class="upd-badge" id="about-upd" title="${T('检查更新 / 立即更新')}">${T('检测中…')}</button></span></div>
          <div class="about-row"><span>${T('作者')}</span><b>PeerLessSoul</b></div>
          <div class="about-row"><span>${T('项目地址')}</span><a href="https://github.com/CNKM/mxui-rs">https://github.com/CNKM/mxui-rs</a></div>
        </div>
        <div class="about-tip">${T('只是 MAME 的 GUI 外壳：需要本机已有能正常运行的 MAME，不包含 MAME 与游戏 ROM。请先把 MAME 本身跑顺，再接入本界面；游戏 ROM 请自行准备。')}</div>
      </div>`;
      const ub = body.querySelector('#about-upd');
      if (ub) {
        ub.addEventListener('click', aboutUpdateClick);
        syncAboutBadge();
        api('/api/update').then((u) => { S.update = u; syncAboutBadge(); }).catch(() => {});
      }
    }
    enhanceControls(body);
  };
  m.querySelectorAll('.modal-tab').forEach((b) => b.addEventListener('click', () => { harvest(); curTab = b.dataset.st; renderTab(); }));
  await renderTab();

  m.querySelector('#set-save').addEventListener('click', async () => {
    if (curTab === 'ini') {
      if (body._iniSave) await body._iniSave();
      return;
    }
    harvest();
    const next = draft;
    const namesChanged = (next.names_list || '') !== (cfg.names_list || '');
    try {
      const r = await api('/api/settings', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(next) });
      if (r.ok) {
        // a language change reloads the page so every label is rebuilt in the new language
        if ((next.lang === 'en' ? 'en' : 'zh') !== (window.LANG_CODE === 'en' ? 'en' : 'zh')) { location.reload(); return; }
        toast(T('设置已保存'), '', 'ok');
        closeModal();
        await pollState();
        applyConfigToUi(); // view / icon size / rail state take effect at once
        applyTheme(next.theme || 'aurora');
        await loadFolders();
        reloadList();
        // 游戏名称列表变了：弹进度框等后台导入完成（避免用户以为没反应直接关程序）
        if (namesChanged) openNamesModal();
      }
    } catch (e) { toast(T('保存失败'), e.message, 'err'); }
  });
}

function applyTheme(theme) {
  const root = document.documentElement;
  const themes = {
    aurora: ['#22d3ee', '#818cf8', '#e879f9'],
    ember: ['#fb923c', '#f43f5e', '#f59e0b'],
    matrix: ['#34d399', '#22d3ee', '#a3e635'],
  };
  const c = themes[theme] || themes.aurora;
  root.style.setProperty('--accent', c[0]);
  root.style.setProperty('--accent-2', c[1]);
  root.style.setProperty('--accent-3', c[2]);
  root.style.setProperty('--grad', `linear-gradient(135deg, ${c[0]} 0%, ${c[1]} 48%, ${c[2]} 100%)`);
  root.style.setProperty('--grad-soft', `linear-gradient(135deg, ${hexA(c[0], .18)}, ${hexA(c[1], .18)} 50%, ${hexA(c[2], .18)})`);
}
function hexA(hex, a) {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255},${(n >> 8) & 255},${n & 255},${a})`;
}

/* ---------------- hero ---------------- */
// current list context (folder + search text + filters), used by 随机 and by the hero while searching
function contextParams() {
  const p = new URLSearchParams();
  p.set('folder', S.folder);
  if (S.q.trim()) p.set('q', S.q.trim());
  p.set('mt', S.filters.mt); p.set('rt', S.filters.rt); p.set('ds', S.filters.ds); p.set('ct', S.filters.ct);
  p.set('me', S.filters.me); p.set('st', S.filters.st); p.set('chd', S.filters.chd);
  return p;
}
let heroSeq = 0; // only the newest loadHero() call may touch the hero card
let heroAbort = null; // cancels the in-flight pick when a newer loadHero() starts
async function loadHero() {
  const seq = ++heroSeq;
  if (heroAbort) { try { heroAbort.abort(); } catch (e) { /* ignore */ } }
  const ac = new AbortController();
  heroAbort = ac;
  const opts = { signal: ac.signal };
  $('#hero').classList.remove('hidden');
  // a new pick is on its way: the game still shown on the card must not be launchable
  const playBtn = $('#hero-play'), detailBtn = $('#hero-detail');
  playBtn.disabled = true;
  detailBtn.disabled = true;
  try {
    // No search: prefer a playable machine with full ROMs so the hero has art.
    // Searching: pick from the current search/filter result set, so the hero stays relevant and
    // never needs to hide while typing.
    let r;
    if (S.q.trim()) {
      r = await api('/api/random?' + contextParams().toString(), opts);
      if (seq !== heroSeq) return;
      if (!r.name) { $('#hero').classList.add('hidden'); S.heroName = null; return; }
    } else {
      const rf = (S.folder === 'all' || S.folder === 'available') ? 'available' : S.folder;
      r = await api('/api/random?folder=' + encodeURIComponent(rf), opts);
      if (seq !== heroSeq) return;
      if (!r.name && rf !== S.folder) {
        r = await api('/api/random?folder=' + encodeURIComponent(S.folder), opts);
        if (seq !== heroSeq) return;
      }
    }
    const name = r.name;
    if (!name) { $('#hero-title').textContent = T('暂无游戏'); S.heroName = null; return; }
    S.heroName = name;
    showHeroRating(r.score ?? 5);
    const d = await api('/api/game/' + encodeURIComponent(name), opts);
    if (seq !== heroSeq) return;
    S.hero = d;
    const loc = d.localized || '';
    $('#hero-title').textContent = loc || d.description || d.name;
    $('#hero-sub').textContent = loc ? (d.description || '') : '';
    $('#hero-meta').innerHTML = [
      `<span class="meta-chip accent mono">${esc(d.name)}</span>`,
      `<span class="meta-chip"><b>${esc(d.year || '----')}</b></span>`,
      `<span class="meta-chip">${esc(d.manufacturer || T('未知厂商'))}</span>`,
      d.audit && d.audit.available ? `<span class="meta-chip ok">${T('✓ 可运行')}</span>` : `<span class="meta-chip bad">${T('✕ ROM 不完整')}</span>`,
      d.players ? `<span class="meta-chip">${d.players}P</span>` : '',
      d.drv_status === 0 ? '<span class="meta-chip ok">Good</span>' : d.drv_status === 1 ? '<span class="meta-chip warn">Imperfect</span>' : '<span class="meta-chip bad">Preliminary</span>',
    ].filter(Boolean).join('');
    const artUrl = `/api/art/title/${encodeURIComponent(name)}`;
    const artEl = $('#hero-art');
    const probe = new Image();
    probe.onload = () => { if (S.heroName === name) artEl.style.backgroundImage = `url("${artUrl}")`; };
    probe.onerror = () => {
      const snap = new Image();
      snap.onload = () => { if (S.heroName === name) artEl.style.backgroundImage = `url("/api/art/snap/${encodeURIComponent(name)}")`; };
      snap.onerror = () => { artEl.style.backgroundImage = ''; };
      snap.src = `/api/art/snap/${encodeURIComponent(name)}`;
    };
    probe.src = artUrl;
    const st = S.info || {};
    const favCount = S.folders.find((f) => f.id === 'favorite')?.count || 0;
    const availCount = S.folders.find((f) => f.id === 'available')?.count || 0;
    $('#hero-stats').innerHTML = `
      <div class="stat-tile hot"><span>${T('机台总数')}</span><b>${fmtNum(st.machine_count)}</b></div>
      <div class="stat-tile"><span>${T('可运行')}</span><b>${fmtNum(availCount)}</b></div>
      <div class="stat-tile"><span>${T('收藏')}</span><b>${fmtNum(favCount)}</b></div>
      <div class="stat-tile"><span>${T('上次运行')}</span><b style="font-size:12px">${esc((st.config && st.config.last_machine) || '—')}</b></div>`;
  } catch (e) { /* ignore */ } finally {
    if (seq === heroSeq) { playBtn.disabled = false; detailBtn.disabled = false; }
  }
}
$('#hero-play').addEventListener('click', () => { if (S.heroName) runMachine(S.heroName); });
$('#hero-detail').addEventListener('click', () => { if (S.heroName) selectMachine(S.heroName); });
$('#hero-shuffle').addEventListener('click', () => loadHero());
function showDetailRating(score) {
  const el = $('#d-rate-score');
  if (!el) return;
  el.textContent = score;
  el.classList.toggle('hi', score > 0);
  el.classList.toggle('lo', score < 0);
  $('#d-rate-down').disabled = score <= -10;
  $('#d-rate-up').disabled = score >= 10;
}
async function rateDetail(delta) {
  if (!S.detail) return;
  const name = S.detail.name;
  try {
    const r = await api('/api/random/rate', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name, delta }) });
    if (r.ok) {
      S.detail.score = r.score;
      showDetailRating(r.score);
      if (S.heroName === name) showHeroRating(r.score);
      toast(`${T('好玩度')} ${r.score}`, r.score > 0 ? T('越高，随机精选越容易抽到它') : r.score < 0 ? T('越低，随机到的概率越低') : T('默认（0）'), 'ok');
      const row = document.querySelector(`#list-items [data-name="${CSS.escape(name)}"]`);
      if (row) updateRowRating(row, r.score);
    }
  } catch (e) { toast(T('调整失败'), e.message, 'err'); }
}
// keep the row's 好玩度 badge in sync without touching the ROM / driver badges
function updateRowRating(row, score) {
  const badges = row.querySelector('.row-badges');
  if (!badges) return;
  const cur = badges.querySelector('.badge.rate');
  if (score === 0) { if (cur) cur.remove(); return; }
  const cls = 'badge rate ' + (score > 0 ? 'ok' : 'bad');
  const text = `${T('好玩度')} ${score}`;
  const title = T('好玩度 {n}（-10 ~ 10）', { n: score });
  if (cur) { cur.className = cls; cur.title = title; cur.textContent = text; return; }
  const el = document.createElement('span');
  el.className = cls; el.title = title; el.textContent = text;
  const dot = badges.querySelector('.dot'); // order: 已玩, 好玩度, 驱动点, ROM, …
  if (dot) badges.insertBefore(el, dot); else badges.appendChild(el);
}
function showHeroRating(score) {
  const el = $('#rate-score');
  el.textContent = score;
  el.classList.toggle('hi', score > 0);
  el.classList.toggle('lo', score < 0);
  $('#rate-down').disabled = score <= -10;
  $('#rate-up').disabled = score >= 10;
}
async function rateHero(delta) {
  if (!S.heroName) return;
  try {
    const r = await api('/api/random/rate', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name: S.heroName, delta }) });
    if (r.ok) {
      showHeroRating(r.score);
      toast(`${T('好玩度')} ${r.score}`, r.score > 0 ? T('越高，随机精选越容易抽到它') : r.score < 0 ? T('越低，随机到的概率越低') : T('默认（0）'), 'ok');
    }
  } catch (e) { toast(T('调整失败'), e.message, 'err'); }
}
$('#rate-down').addEventListener('click', () => rateHero(-1));
$('#rate-up').addEventListener('click', () => rateHero(1));

// behave like a native app window: no browser right-click menu (inputs keep it for copy/paste)
document.addEventListener('contextmenu', (e) => {
  const t = e.target;
  if (t && t.closest && t.closest('input, textarea, [contenteditable="true"]')) return;
  e.preventDefault();
});

// WebView2 cannot open new windows, so any external http(s) link goes to the system browser
document.addEventListener('click', (e) => {
  const a = e.target && e.target.closest ? e.target.closest('a[href^="http://"], a[href^="https://"]') : null;
  if (!a) return;
  e.preventDefault();
  fetch('/api/open-url?u=' + encodeURIComponent(a.href)).catch(() => {});
});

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
    if ($('#search').value !== S.q) { onSearchInput(); jumpFirstOnLoad = true; }
    else if (S.total == null) jumpFirstOnLoad = true;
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
let jumpFirstOnLoad = false;
function selectFirstResult() {
  if (!(S.total > 0)) return false;
  $('#list-wrap').scrollTop = 0;
  S.selIdx = 0;
  const inp = $('#search');
  if (inp) inp.blur();
  const r = S.cache.get(0);
  if (r) selectMachine(r.n);
  else fetchChunk(0, listGen).then(() => { const rr = S.cache.get(0); if (rr) selectMachine(rr.n); });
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
  const targetTop = S.view === 'list' ? idx * ROW_H : Math.floor(idx / Math.max(1, gridCols())) * 226;
  if (targetTop < wrap.scrollTop + 40 || targetTop > wrap.scrollTop + wrap.clientHeight - 80) wrap.scrollTop = Math.max(0, targetTop - 80);
  if (r) selectMachine(r.n);
  else { fetchChunk(Math.floor(idx / CHUNK), listGen).then(() => { const rr = S.cache.get(idx); if (rr) selectMachine(rr.n); }); }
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
/* ---------------- 校验 ROM 弹窗 ---------------- */
const auditUi = { open: false, seen: false, done: false, t0: 0 };
function openAuditModal() {
  if ($('#modal-root').lastElementChild) closeModal(true);
  const html = `
    <div class="modal-head"><h3>${T('校验 ROM')}</h3></div>
    <div class="modal-body">
      <div class="boot-stage"><span id="audit-stage">${T('正在启动校验…')}</span><span class="bs-pct" id="audit-pct"></span></div>
      <div class="boot-bar indet" id="audit-bar"><i id="audit-fill"></i></div>
      <div class="audit-result hidden" id="audit-result"></div>
    </div>
    <div class="modal-foot"><button class="btn primary" id="audit-close" disabled>${T('校验中…')}</button></div>`;
  auditUi.open = true; auditUi.seen = false; auditUi.done = false; auditUi.t0 = Date.now();
  modalLocked = true; // stay open until the result is on screen
  const m = openModal(html, { cls: 'audit-modal', onClose: () => { auditUi.open = false; modalLocked = false; } });
  m.querySelector('#audit-close').addEventListener('click', () => closeModal());
}
function unlockAudit() {
  modalLocked = false;
  const btn = $('#audit-close');
  if (btn) { btn.disabled = false; btn.textContent = T('关闭'); }
}
function showAuditResult(sm, note) {
  const res = $('#audit-result');
  if (!res) return;
  if (!sm) {
    res.innerHTML = `<div class="ar-title">${T('校验结果')}</div><div class="ar-note">${esc(note || T('校验完成'))}</div>`;
    res.classList.remove('hidden');
    return;
  }
  res.innerHTML = `
    <div class="ar-title">${T('校验结果')}</div>
    <div class="ar-grid">
      <div class="ar-item"><span>${T('可运行')}</span><b>${fmtNum(sm.available)}</b><small>/ ${fmtNum(sm.machines)} ${T('台')}</small></div>
      <div class="ar-item"><span>${T('ROM 完整')}</span><b>${fmtNum(sm.roms_good)}</b><small>/ ${fmtNum(sm.roms_total)}</small></div>
      <div class="ar-item"><span>${T('缺 ROM')}</span><b>${fmtNum(sm.missing)}</b><small>${T('台')}</small></div>
      <div class="ar-item"><span>${T('坏 ROM')}</span><b>${fmtNum(sm.bad)}</b><small>${T('台')}</small></div>
      <div class="ar-item"><span>${T('CHD 完整')}</span><b>${fmtNum(sm.chds_good)}</b><small>/ ${fmtNum(sm.chds_total)}</small></div>
    </div>`;
  res.classList.remove('hidden');
}
function updateAuditModal(st, prog) {
  if (!auditUi.open) return;
  const stageEl = $('#audit-stage');
  if (!stageEl) return;
  const bar = $('#audit-bar'), fill = $('#audit-fill'), pctEl = $('#audit-pct'), res = $('#audit-result');
  if (prog && (prog.stage === 'error' || prog.stage === 'audit-error')) {
    // the audit failed: show the reason, never pretend it finished with the old summary
    auditUi.seen = true; auditUi.done = true;
    bar.classList.remove('indet');
    fill.style.width = '0%';
    stageEl.textContent = T('校验失败');
    pctEl.textContent = '';
    res.innerHTML = `<div class="ar-title">${T('校验失败')}</div><div class="ar-note">${esc(prog.msg || T('未知错误'))}</div>`;
    res.classList.remove('hidden');
    unlockAudit();
    return;
  }
  const active = prog && prog.stage && prog.stage !== 'idle';
  if (active) {
    auditUi.seen = true;
    res.classList.add('hidden');
    stageEl.textContent = STAGE_LABEL[prog.stage] || prog.stage;
    if (prog.total > 0) {
      const pct = Math.min(100, Math.round((prog.cur / prog.total) * 100));
      bar.classList.remove('indet');
      fill.style.width = pct + '%';
      pctEl.textContent = `${fmtNum(prog.cur)} / ${fmtNum(prog.total)} · ${pct}%`;
    } else {
      bar.classList.add('indet');
      pctEl.textContent = prog.cur > 0 ? `${fmtNum(prog.cur)} ${T('台')}` : '';
    }
    return;
  }
  if (!auditUi.seen && Date.now() - auditUi.t0 < 1500) return; // 等后台把进度挂上来
  if (auditUi.done) return;
  auditUi.done = true;
  bar.classList.remove('indet');
  fill.style.width = '100%';
  stageEl.textContent = T('校验完成');
  pctEl.textContent = '';
  showAuditResult(st.audit_summary);
  unlockAudit();
}
$('#btn-audit').addEventListener('click', async () => {
  if (!S.info || !S.info.mame_exe_exists) {
    toast(T('未找到 MAME'), T('请先在「设置 → 路径」里指定 MAME 目录'), 'err');
    return;
  }
  if (S.info.busy) {
    toast(T('正在准备游戏库'), T('请等建库完成后再校验 ROM'), 'err');
    return;
  }
  const ps = (S.info.progress || {}).stage;
  if (ps === 'audit' || ps === 'roms-index') {
    toast(T('正在校验 ROM'), T('请稍候'), 'err');
    return;
  }
  const b = $('#btn-audit'); b.classList.add('spin');
  openAuditModal();
  try { await api('/api/audit', { method: 'POST' }); pollState(); } catch (e) {
    const res = $('#audit-result');
    if (res) { res.innerHTML = `<div class="ar-title">${T('校验失败')}</div><div class="ar-note">${esc(e.message)}</div>`; res.classList.remove('hidden'); }
    unlockAudit();
    toast(T('校验失败'), e.message, 'err');
  }
  setTimeout(() => b.classList.remove('spin'), 4000);
});

/* ---------------- 游戏名称列表导入弹窗 ---------------- */
const namesUi = { open: false, seen: false, done: false, t0: 0 };
function openNamesModal() {
  if ($('#modal-root').lastElementChild) closeModal(true);
  const html = `
    <div class="modal-head"><h3>${T('游戏名称列表')}</h3></div>
    <div class="modal-body">
      <div class="boot-stage"><span id="names-stage">${T('正在导入游戏名称列表…')}</span><span class="bs-pct" id="names-pct"></span></div>
      <div class="boot-bar indet" id="names-bar"><i id="names-fill"></i></div>
      <div class="audit-result hidden" id="names-result"></div>
    </div>
    <div class="modal-foot"><button class="btn primary" id="names-close" disabled>${T('导入中…')}</button></div>`;
  namesUi.open = true; namesUi.seen = false; namesUi.done = false; namesUi.t0 = Date.now();
  modalLocked = true; // 导入完成前不允许关闭
  const m = openModal(html, { cls: 'audit-modal', onClose: () => { namesUi.open = false; modalLocked = false; } });
  m.querySelector('#names-close').addEventListener('click', () => closeModal());
}
function unlockNames() {
  modalLocked = false;
  const btn = $('#names-close');
  if (btn) { btn.disabled = false; btn.textContent = T('关闭'); }
}
function updateNamesModal(st, prog) {
  if (!namesUi.open) return;
  const stageEl = $('#names-stage');
  if (!stageEl) return;
  const bar = $('#names-bar'), fill = $('#names-fill'), pctEl = $('#names-pct'), res = $('#names-result');
  const p = prog || {};
  if (p.stage === 'error') {
    namesUi.seen = true; namesUi.done = true;
    bar.classList.remove('indet'); fill.style.width = '0%';
    stageEl.textContent = T('导入失败'); pctEl.textContent = '';
    res.innerHTML = `<div class="ar-title">${T('导入失败')}</div><div class="ar-note">${esc(p.msg || T('未知错误'))}</div>`;
    res.classList.remove('hidden');
    unlockNames();
    return;
  }
  if (p.stage === 'names') {
    namesUi.seen = true;
    stageEl.textContent = T('正在导入游戏名称列表…');
    if (p.total > 0) {
      const pct = Math.min(100, Math.round((p.cur / p.total) * 100));
      bar.classList.remove('indet'); fill.style.width = pct + '%';
      pctEl.textContent = pct + '%';
    } else { bar.classList.add('indet'); pctEl.textContent = ''; }
    return;
  }
  if (p.stage && p.stage !== 'idle') {
    // 其它阶段（例如同时换了 MAME 目录触发重建）：照常显示阶段名，继续等 names 阶段
    stageEl.textContent = STAGE_LABEL[p.stage] || p.stage;
    bar.classList.add('indet'); pctEl.textContent = '';
    return;
  }
  // 还没看到 names 阶段：后台任务可能刚启动（busy）——等；空闲了才认为结束
  if (!namesUi.seen && st.busy) return;
  if (namesUi.done) return;
  namesUi.done = true;
  bar.classList.remove('indet'); fill.style.width = '100%';
  stageEl.textContent = T('导入完成'); pctEl.textContent = '';
  const file = (S.cfg && S.cfg.names_list) || '';
  const n = Number(st.names_count) || 0;
  const note = file
    ? T('已导入 {n} 条 · {file}', { n: fmtNum(n), file })
    : T('已恢复默认名称');
  res.innerHTML = `<div class="ar-title">${T('导入完成')}</div><div class="ar-note">${esc(note)}</div>`;
  res.classList.remove('hidden');
  unlockNames();
}

/* ---------------- custom window chrome (frameless WebView2 window) ---------------- */
function initWindowChrome() {
  // Only inside the native window: wry exposes window.ipc.postMessage; a plain browser does not,
  // so the window buttons stay hidden there.
  if (!(window.ipc && typeof window.ipc.postMessage === 'function')) return;
  document.body.classList.add('has-ipc');
  const ipc = (m) => { try { window.ipc.postMessage(m); } catch (e) { /* ignore */ } };
  const maxBtn = $('#win-max');
  const MAX_SVG = '<svg viewBox="0 0 24 24"><rect x="5" y="5" width="14" height="14" rx="2.5"/></svg>';
  const RESTORE_SVG = '<svg viewBox="0 0 24 24"><rect x="4" y="8" width="12" height="12" rx="2.2"/><path d="M8 8V6a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-2"/></svg>';
  const setMaxUi = (on) => {
    if (!maxBtn) return;
    maxBtn.title = on ? T('还原') : T('最大化');
    maxBtn.innerHTML = on ? RESTORE_SVG : MAX_SVG;
  };
  window.__winMax = (on) => {
    document.body.classList.toggle('win-max', !!on);
    setMaxUi(!!on);
  };
  if (typeof window.__WIN_MAX === 'boolean') window.__winMax(window.__WIN_MAX);
  $('#win-min').addEventListener('click', () => ipc('min'));
  maxBtn.addEventListener('click', () => ipc('max'));
  $('#win-close').addEventListener('click', () => ipc('close'));
  const topbar = document.querySelector('.topbar');
  const interactive = (t) => !!(t && t.closest && t.closest('button, input, select, textarea, a, label, .seg, .win-controls, .cselect, .cs-menu, .modal, .popover'));
  topbar.addEventListener('mousedown', (e) => {
    if (e.button !== 0 || interactive(e.target)) return;
    e.preventDefault();
    // second click of a double-click on the title bar toggles maximize; a single press drags
    if (e.detail >= 2) ipc('max');
    else ipc('drag');
  });
}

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

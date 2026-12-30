'use strict';
/* core: helpers, shared state, toast / modal, state poll, rail and folders */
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
function clampIconSize(v) {
  const n = Math.round(Number(v));
  return Math.max(ICON_MIN, Math.min(ICON_MAX, Number.isFinite(n) ? n : ICON_DEFAULT));
}
// single source of truth for the list icon size: CSS vars for the rows, UI.rowH for the virtual list
function applyIconSize(v) {
  const px = clampIconSize(v);
  const changed = px !== UI.iconSize;
  UI.iconSize = px;
  UI.rowH = px + 28;
  const root = document.documentElement.style;
  root.setProperty('--icon-size', px + 'px');
  root.setProperty('--row-h', UI.rowH + 'px');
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

// mutable UI state that is not part of the polled server snapshot (S)
const UI = {
  rowH: ICON_DEFAULT + 28, // list row height in px = icon size + 28 (kept in sync with --row-h by applyIconSize)
  iconSize: ICON_DEFAULT,  // live list icon size in px (what the settings page edits)
  modalLocked: false,      // true while a modal must stay open (e.g. ROM audit / names import in progress)
  pollTimer: null,
  lastCount: -1,
  lastErrMsg: '',
  listGen: 0,
  dataVer: 0,
  lastRenderKey: '',
  rafPending: false,
  rowMap: new Map(),       // list view: row index -> element
  gridMap: new Map(),      // grid view: block index -> row element
  listMode: '',            // 'list' | 'grid'
  listColsSig: '',         // grid columns/card-width signature
  listTotal: -1,
  selectSeq: 0,
  heroSeq: 0,              // only the newest loadHero() call may touch the hero card
  heroAbort: null,         // cancels the in-flight pick when a newer loadHero() starts
  jumpFirstOnLoad: false,
  auditUi: { open: false, seen: false, done: false, t0: 0 },
  namesUi: { open: false, seen: false, done: false, t0: 0 },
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
function closeModal(force = false) {
  if (UI.modalLocked && !force) return;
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
async function pollState() {
  // one poll chain only: a manual call (settings save, audit, boot) replaces the pending timer
  if (UI.pollTimer) { clearTimeout(UI.pollTimer); UI.pollTimer = null; }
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
      if (prog.msg !== UI.lastErrMsg) {
        UI.lastErrMsg = prog.msg || '';
        if (!document.querySelector('#boot-modal')) toast(T('出错'), String(prog.msg || T('未知错误')), 'err');
      }
    } else {
      UI.lastErrMsg = '';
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
    if (st.machine_count !== UI.lastCount) {
      UI.lastCount = st.machine_count;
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
      if (sm && !UI.auditUi.open) {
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
    // 窗口隐藏（最小化 / 切到别的程序）时降频，不必每 2.5 秒查一次库
    const base = S.running || S.busy ? 900 : 2500;
    UI.pollTimer = setTimeout(pollState, document.hidden ? Math.max(base, 15000) : base);
  }
}
document.addEventListener('visibilitychange', () => { if (!document.hidden) pollState(); });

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

// folder labels come from the server as a {zh, en} pair: use the i18n dictionary for the
// Chinese label, and fall back to the English label the server sent when a key is not translated
function folderLabel(f) {
  const k = (f && (f.zh || f.id)) || '';
  const t = T(k);
  if (window.LANG_CODE === 'en' && t === k && f && f.en) return f.en;
  return t;
}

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
  let html = `<div class="rail-search"><input id="rail-q" placeholder="${T('筛选分类…')}" value="${esc(S.railQuery)}"></div>`;
  html += `<div class="rail-label">${T('游戏库')}</div>`;
  for (const f of S.folders) {
    if (f.children) {
      if (q && !f.children.some((c) => (c.zh + c.en + c.id).toLowerCase().includes(q)) && !(f.zh + f.en).toLowerCase().includes(q)) continue;
      const open = S.folderOpen.has(f.id) || (q && f.children.some((c) => (c.zh + c.en + c.id).toLowerCase().includes(q)));
      html += `<div class="rail-group ${open ? 'open' : ''}" data-gid="${esc(f.id)}">`;
      html += `<button class="rail-item ${S.folder === f.id ? 'active' : ''}" data-toggle="${esc(f.id)}"><span class="ri-caret">${RAIL_CARET_SVG}</span><span class="ri-name">${esc(folderLabel(f))}</span><span class="ri-count">${fmtNum(f.count)}</span></button>`;
      html += `<div class="rail-kids">`;
      let kids = f.children;
      if (q) kids = kids.filter((c) => (c.zh + c.en + c.id).toLowerCase().includes(q));
      const showAll = S.folderShowAll.has(f.id) || q;
      const limit = 40;
      const shown = showAll ? kids : kids.slice(0, limit);
      for (const c of shown) {
        html += `<button class="rail-item ${S.folder === c.id ? 'active' : ''}" data-folder="${esc(c.id)}" title="${esc(c.id)}"><span class="ri-name">${esc(folderLabel(c))}</span><span class="ri-count">${fmtNum(c.count)}</span></button>`;
      }
      if (!showAll && kids.length > limit) {
        html += `<button class="rail-more" data-more="${esc(f.id)}">+ ${kids.length - limit} ${T('更多')}</button>`;
      }
      html += `</div></div>`;
    } else {
      if (q && !(f.zh + f.en + f.id).toLowerCase().includes(q)) continue;
      html += `<button class="rail-item ${S.folder === f.id ? 'active' : ''}" data-folder="${esc(f.id)}"><span class="ri-ico">${railIcon(f.id)}</span><span class="ri-name">${esc(folderLabel(f))}</span><span class="ri-count">${fmtNum(f.count)}</span></button>`;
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
    if (f.id === id) return [folderLabel(f)];
    if (f.children) for (const c of f.children) if (c.id === id) return [folderLabel(f), folderLabel(c)];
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

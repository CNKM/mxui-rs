/* core: state poll, folders / rail, filters, settings persistence, status bar */
import { $, $$, esc, fmtNum, debounce, api, apiPost, getSettings } from './util.js';
import { T, LANG_CODE } from './i18n.js';
import { S, UI, ICON_MIN, ICON_MAX, ICON_DEFAULT, SORT_DESC } from './state.js';
import { toast } from './ui.js';
import { emitState } from './hooks.js';
import { bus } from './bus.js';

export function clampIconSize(v) {
  const n = Math.round(Number(v));
  return Math.max(ICON_MIN, Math.min(ICON_MAX, Number.isFinite(n) ? n : ICON_DEFAULT));
}
// single source of truth for the list icon size: CSS vars for the rows, UI.rowH for the virtual list
function applyIconSize(v) {
  const px = clampIconSize(v);
  UI.iconSize = px;
  UI.rowH = px + 28;
  const root = document.documentElement.style;
  root.setProperty('--icon-size', px + 'px');
  root.setProperty('--row-h', UI.rowH + 'px');
}

/* ---------------- status ---------------- */
function setStatus(text, kind = 'ok') {
  const el = $('#status-text');
  if (el.textContent !== text) el.textContent = text;
  const d = $('#status-dot');
  const cls = 'pulse-dot' + (kind === 'busy' ? ' busy' : kind === 'err' ? ' err' : '');
  if (d.className !== cls) d.className = cls;
}

export const STAGE_LABEL = {
  init: T('正在初始化数据库'),
  listxml: T('正在读取 MAME 机台列表 (-listxml)'),
  'db-import': T('正在写入 SQLite 数据库'),
  dats: T('正在导入 DAT 资料'),
  names: T('正在导入游戏名称列表'),
  'roms-index': T('正在索引 ROM 压缩包'),
  audit: T('正在校验 ROM'),
};

/* ---------------- state poll ---------------- */
const pollUi = {
  timer: null,
  lastCount: -1,
  lastErrMsg: '',
  lastExitAt: 0,
  lastAuditAt: undefined,
  busy: false,
  running: false,
  configWarned: false, // config.json startup warning already shown
  foldersErr: '',      // last folder-load error already toasted (no repeat spam)
  lastFolderErr: '',   // last "save last folder" error already toasted
};
function applyStatus(st) {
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
}
function applyRunning(st) {
  const r = st.running;
  const runEl = $('#status-running');
  const stopBtn = $('#btn-stop');
  if (r) {
    runEl.innerHTML = `<span class="run-pill"><span class="dot ok"></span>${T('运行中 ·')} ${esc(r.name)}</span>`;
    stopBtn.classList.remove('hidden');
    pollUi.running = true;
  } else {
    runEl.innerHTML = '';
    stopBtn.classList.add('hidden');
    pollUi.running = false;
  }
}
function applyExit(st, first) {
  if (!st.last_exit || st.last_exit.at === pollUi.lastExitAt) return;
  if (pollUi.lastExitAt !== 0 || !first) {
    const le = st.last_exit;
    if (le.code === 0) toast(T('已退出：{name}', { name: le.name }), T('进程正常结束'), 'ok');
    else toast(T('进程退出（代码 {code}）：{name}', { code: le.code, name: le.name }), (le.stderr || le.stdout || '').slice(-500), 'err');
  }
  pollUi.lastExitAt = st.last_exit.at;
}
async function applyCounts(st, first) {
  // collect what needs a refresh, then run each refresh at most once per poll (the three
  // triggers often fire in the same tick: machine count, build finished, audit finished)
  let needFolders = false, needList = false, needHero = false;
  if (st.machine_count !== pollUi.lastCount) {
    pollUi.lastCount = st.machine_count;
    $('#rail-count').textContent = fmtNum(st.machine_count) + T(' 台');
    $('#rail-build').textContent = st.build ? ('MAME ' + st.build.split(' ')[0]) : 'MAME —';
    if (!first) { needFolders = true; needList = true; }
  }
  if (st.busy !== pollUi.busy) {
    pollUi.busy = st.busy;
    if (!st.busy && !first) { needFolders = true; needList = true; needHero = true; }
  }
  // ROM 校验结束：刷新计数（结果弹窗 / toast 由 modals.js 的 onState 钩子负责）
  if (st.audit_at && pollUi.lastAuditAt !== undefined && st.audit_at !== pollUi.lastAuditAt) {
    needFolders = true; needList = true; needHero = true;
  }
  if (st.audit_at) pollUi.lastAuditAt = st.audit_at;
  if (needFolders) await loadFolders();
  if (needList) bus.reloadList();
  if (needHero) bus.loadHero();
}

export async function pollState() {
  // one poll chain only: a manual call (settings save, audit, boot) replaces the pending timer
  if (pollUi.timer) { clearTimeout(pollUi.timer); pollUi.timer = null; }
  try {
    const st = await api('/api/state');
    const first = !S.info;
    S.info = st;
    S.cfg = st.config;
    if (first) {
      if (st.version) document.querySelectorAll('.app-ver').forEach((el) => { el.textContent = 'v' + st.version; });
      applyConfigToUi();
      // the saved exclusions are part of the config: reflect them in the rail + chips right away
      // (loadFolders may have rendered the rail before this first state poll came back)
      renderRail();
      renderFilterChips();
    }
    // config.json existed but could not be read/parsed at startup: the broken file was backed
    // up and defaults are in use — tell the user once
    if (st.config_warning && !pollUi.configWarned) {
      pollUi.configWarned = true;
      const w = st.config_warning;
      const msg = w.kind === 'parse'
        ? T('config.json 无法解析，已备份为 {file} 并恢复默认设置', { file: w.detail || '' })
        : T('读取 config.json 失败：{err}', { err: w.detail || '' });
      toast(T('配置已恢复默认'), msg, 'err');
    }
    const prog = st.progress || {};
    applyStatus(st);
    // surface a background failure once (the boot overlay shows the details itself while visible)
    if (prog.stage === 'error') {
      if (prog.msg !== pollUi.lastErrMsg) {
        pollUi.lastErrMsg = prog.msg || '';
        if (!document.querySelector('#boot-modal')) toast(T('出错'), String(prog.msg || T('未知错误')), 'err');
      }
    } else {
      pollUi.lastErrMsg = '';
    }
    emitState(st, prog); // boot overlay, progress modals, last-run tile
    applyRunning(st);
    applyExit(st, first);
    await applyCounts(st, first);
  } catch (e) {
    setStatus(T('无法连接后端'), 'err');
  } finally {
    // 窗口隐藏（最小化 / 切到别的程序）时降频，不必每 2.5 秒查一次库
    const base = pollUi.running || pollUi.busy ? 900 : 2500;
    pollUi.timer = setTimeout(pollState, document.hidden ? Math.max(base, 15000) : base);
  }
}
document.addEventListener('visibilitychange', () => {
  document.body.classList.toggle('anim-paused', document.hidden); // pause the aurora blobs while hidden
  if (!document.hidden) pollState();
});

// the sort direction button shows the current direction (↑ ascending / ↓ descending) and
// switches it on click; its tooltip / aria-label follow the state and language
export function syncSortDirBtn() {
  const b = $('#sort-dir');
  if (!b) return;
  const asc = !!S.asc;
  b.classList.toggle('asc', asc);
  const tip = asc ? T('升序（点击切换为降序）') : T('降序（点击切换为升序）');
  b.title = tip;
  b.setAttribute('aria-label', tip);
}
export function applyConfigToUi() {
  const cfg = S.cfg || {};
  S.view = cfg.view === 'grid' ? 'grid' : 'list';
  S.excluded = Array.isArray(cfg.excluded) ? cfg.excluded.filter((x) => typeof x === 'string') : [];
  // sort order and direction are saved in config.json (`sort` / `sort_dir`): restore both on start;
  // an empty / missing sort_dir follows the field's natural direction
  const sortSel = $('#sort');
  S.sort = typeof cfg.sort === 'string' && Array.from(sortSel.options).some((o) => o.value === cfg.sort) ? cfg.sort : 'desc';
  S.asc = cfg.sort_dir === 'asc' ? true : cfg.sort_dir === 'desc' ? false : !SORT_DESC.has(S.sort);
  $$('#view-seg button').forEach((b) => b.classList.toggle('active', b.dataset.view === S.view));
  sortSel.value = S.sort;
  syncSortDirBtn();
  applyIconSize(cfg.icon_size || ICON_DEFAULT);
  applyRailState(!!cfg.rail_collapsed);
}
function applyRailState(collapsed) {
  const lay = $('#layout');
  if (lay) lay.classList.toggle('rail-collapsed', collapsed);
  // the top-bar toggle is only shown while the rail is hidden; an open rail carries its own
  // collapse button at the top (#rail-collapse inside .rail-head)
  const rb = $('#btn-rail');
  if (rb) {
    rb.classList.toggle('hidden', !collapsed);
    rb.classList.toggle('active', collapsed);
    rb.title = T('展开左侧栏');
    rb.setAttribute('aria-label', T('展开左侧栏'));
    rb.setAttribute('aria-pressed', String(!collapsed));
  }
  renderCurFolder(); // the chip's hint depends on whether the rail is visible
}
// when the rail opens, reveal the current category: open the group that holds the selected
// child, or the group itself when the current category is a group row
export function revealActiveFolder() {
  if (S.folder && S.folder !== 'all') {
    for (const f of S.folders) {
      if (f.id === S.folder && f.children) { railUi.open.add(f.id); break; }
      if (f.children && f.children.some((c) => c.id === S.folder)) { railUi.open.add(f.id); break; }
    }
  }
  renderRail();
}
// write one small change into the saved config without clobbering the other fields: read the
// current file back first, merge, save (the backend serializes all config writes)
export async function persistSetting(patch) {
  try {
    const cur = await getSettings();
    const r = await apiPost('/api/settings', Object.assign({}, cur, patch));
    if (r && r.ok) {
      if (S.cfg) Object.assign(S.cfg, patch);
      if (patch.excluded) S.excluded = patch.excluded.slice();
      if (r.warning) toast(T('设置已保存'), r.warning, 'err');
      return true;
    }
    return false;
  } catch (e) { toast(T('保存失败'), e.message, 'err'); return false; }
}
export async function toggleRail() {
  const lay = $('#layout');
  if (!lay) return;
  const collapsed = !lay.classList.contains('rail-collapsed');
  applyRailState(collapsed);
  if (!collapsed) revealActiveFolder();
  if (S.cfg) S.cfg.rail_collapsed = collapsed;
  requestAnimationFrame(() => bus.doRenderVisible());
  await persistSetting({ rail_collapsed: collapsed });
}

/* ---------------- folders / rail ---------------- */
export async function loadFolders() {
  try {
    const data = await api('/api/folders');
    S.folders = data.folders || [];
    S.favSet = new Set(data.favorites || []);
    pollUi.foldersErr = '';
    renderRail();
    bus.updateResultInfo();
    if (S.info) bus.renderHeroStats(); // 收藏 / ROM 完整 counts
  } catch (e) {
    // a failed folder refresh must not look like an empty library: tell the user once per error
    const msg = (e && e.message) || T('未知错误');
    if (msg !== pollUi.foldersErr) { pollUi.foldersErr = msg; toast(T('加载分类失败'), msg, 'err'); }
  }
}

// folder labels come from the server as a {zh, en} pair: use the i18n dictionary for the
// Chinese label, and fall back to the English label the server sent when a key is not translated
function folderLabel(f) {
  const k = (f && (f.zh || f.id)) || '';
  const t = T(k);
  if (LANG_CODE === 'en' && t === k && f && f.en) return f.en;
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

// rail-owned state (search text, expanded groups, "show all" groups)
const railUi = { query: '', open: new Set(), showAll: new Set() };

// rail nodes that map to a SQL predicate and can therefore be globally excluded (config.excluded)
const NO_EXCLUDE = new Set(['', 'all', 'group:type', 'group:dump', 'group:clone', 'group:custom']);
export function canExclude(id) { return !!id && !NO_EXCLUDE.has(id); }
function isExcluded(id) { return S.excluded.includes(id); }
function exBtn(id) {
  const on = isExcluded(id);
  return `<span class="rail-ex${on ? ' on' : ''}" data-ex="${esc(id)}" role="button" tabindex="-1" title="${on ? T('取消排除') : T('排除该分类（列表与随机都不再出现）')}">⊘</span>`;
}
// toggle a global exclusion: saved into config.json (`excluded`) and applied to the list, the
// random pick and the hero (server-side WHERE), whatever folder is selected
export async function toggleExclude(id) {
  if (!canExclude(id)) return;
  const prev = S.excluded.slice();
  const i = S.excluded.indexOf(id);
  if (i >= 0) S.excluded.splice(i, 1); else S.excluded.push(id);
  if (S.cfg) S.cfg.excluded = S.excluded.slice();
  renderRail();
  renderFilterChips();
  bus.reloadList();
  bus.loadHero();
  const ok = await persistSetting({ excluded: S.excluded.slice() });
  if (!ok) {
    // saving failed: roll the local state back so the UI keeps matching config.json
    S.excluded = prev;
    if (S.cfg) S.cfg.excluded = prev.slice();
    renderRail();
    renderFilterChips();
    bus.reloadList();
    bus.loadHero();
  }
}

function renderRail() {
  const tree = $('#rail-tree');
  const q = railUi.query.trim().toLowerCase();
  let html = `<div class="rail-search"><input id="rail-q" placeholder="${T('筛选分类…')}" value="${esc(railUi.query)}"></div>`;
  html += `<div class="rail-label">${T('游戏库')}</div>`;
  for (const f of S.folders) {
    if (f.children) {
      if (q && !f.children.some((c) => (c.zh + c.en + c.id).toLowerCase().includes(q)) && !(f.zh + f.en).toLowerCase().includes(q)) continue;
      const open = railUi.open.has(f.id) || (q && f.children.some((c) => (c.zh + c.en + c.id).toLowerCase().includes(q)));
      html += `<div class="rail-group ${open ? 'open' : ''}" data-gid="${esc(f.id)}">`;
      html += `<button class="rail-item ${S.folder === f.id ? 'active' : ''}${isExcluded(f.id) ? ' excluded' : ''}" data-toggle="${esc(f.id)}"><span class="ri-caret">${RAIL_CARET_SVG}</span><span class="ri-name">${esc(folderLabel(f))}</span>${canExclude(f.id) ? exBtn(f.id) : ''}<span class="ri-count">${fmtNum(f.count)}</span></button>`;
      html += `<div class="rail-kids">`;
      let kids = f.children;
      if (q) kids = kids.filter((c) => (c.zh + c.en + c.id).toLowerCase().includes(q));
      const showAll = railUi.showAll.has(f.id) || q;
      const limit = 40;
      const shown = showAll ? kids : kids.slice(0, limit);
      for (const c of shown) {
        html += `<button class="rail-item ${S.folder === c.id ? 'active' : ''}${isExcluded(c.id) ? ' excluded' : ''}" data-folder="${esc(c.id)}" title="${esc(c.id)}"><span class="ri-name">${esc(folderLabel(c))}</span>${canExclude(c.id) ? exBtn(c.id) : ''}<span class="ri-count">${fmtNum(c.count)}</span></button>`;
      }
      if (!showAll && kids.length > limit) {
        html += `<button class="rail-more" data-more="${esc(f.id)}">+ ${kids.length - limit} ${T('更多')}</button>`;
      }
      html += `</div></div>`;
    } else {
      if (q && !(f.zh + f.en + f.id).toLowerCase().includes(q)) continue;
      html += `<button class="rail-item ${S.folder === f.id ? 'active' : ''}${isExcluded(f.id) ? ' excluded' : ''}" data-folder="${esc(f.id)}"><span class="ri-ico">${railIcon(f.id)}</span><span class="ri-name">${esc(folderLabel(f))}</span>${canExclude(f.id) ? exBtn(f.id) : ''}<span class="ri-count">${fmtNum(f.count)}</span></button>`;
    }
  }
  tree.innerHTML = html;
  renderCurFolder();
  const rq = $('#rail-q');
  if (rq) {
    rq.addEventListener('input', debounce((e) => { railUi.query = e.target.value; renderRail(); const el = $('#rail-q'); if (el) { el.focus(); el.setSelectionRange(el.value.length, el.value.length); } }, 160));
  }
}

$('#rail-tree').addEventListener('click', (e) => {
  const ex = e.target.closest('[data-ex]');
  if (ex) { e.preventDefault(); e.stopPropagation(); toggleExclude(ex.dataset.ex); return; }
  const t = e.target.closest('[data-folder],[data-toggle],[data-more]');
  if (!t) return;
  if (t.dataset.toggle) {
    const id = t.dataset.toggle;
    if (railUi.open.has(id)) railUi.open.delete(id); else railUi.open.add(id);
    // a group row is selectable too: the list (and the search) then covers every machine in
    // the group, and the current-category chip shows the group name
    if (S.folder !== id) setFolder(id); else renderRail();
    return;
  }
  if (t.dataset.more) { railUi.showAll.add(t.dataset.more); renderRail(); return; }
  if (t.dataset.folder) {
    setFolder(t.dataset.folder);
  }
});

export function syncQuickButtons() {
  const f = $('#btn-fav');
  if (f) f.classList.toggle('active', S.folder === 'favorite');
}
export function setFolder(id) {
  S.folder = id;
  syncQuickButtons();
  renderRail();
  bus.reloadList();
  bus.loadHero();
  // remember the choice so the next start restores it
  if (S.cfg && S.cfg.last_folder !== id) {
    S.cfg.last_folder = id;
    apiPost('/api/last-folder', { folder: id }).catch((e) => {
      // the switch itself worked; only the "remember it" write failed: warn once per error
      const msg = (e && e.message) || T('未知错误');
      if (msg !== pollUi.lastFolderErr) {
        pollUi.lastFolderErr = msg;
        toast(T('已切换分类，但未能保存到配置'), msg, 'err');
      }
    });
  }
}
export function findFolder(id) {
  for (const f of S.folders) {
    if (f.id === id) return f;
    if (f.children) for (const c of f.children) if (c.id === id) return c;
  }
  return null;
}

// "当前分类" shown in the list bar (before the sort dropdown): the list and the search box
// only work inside the selected folder, which is invisible once the left rail is collapsed.
const FOLDER_FALLBACK = { all: T('全部游戏'), favorite: T('收藏夹'), available: T('ROM 完整'), unavailable: T('ROM 不完整') };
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
    chips.push({ key: 'mt', text: T('类型：') + (names.join(' / ') || T('无')) });
  }
  if (f.rt !== 3) chips.push({ key: 'rt', text: f.rt === 1 ? T('仅可运行') : T('仅不可运行') });
  if (f.ds !== 7) {
    const n = [f.ds & 1 ? 'Good' : '', f.ds & 2 ? 'Imperfect' : '', f.ds & 4 ? 'Preliminary' : ''].filter(Boolean);
    chips.push({ key: 'ds', text: T('模拟：') + (n.join('/') || T('无')) });
  }
  if (f.ct !== 3) chips.push({ key: 'ct', text: f.ct === 1 ? T('仅原版') : T('仅克隆') });
  if (f.me !== 3) chips.push({ key: 'me', text: f.me === 1 ? T('仅机械机台') : T('仅非机械') });
  if (f.st !== 3) chips.push({ key: 'st', text: f.st === 1 ? T('仅含采样') : T('仅无采样') });
  if (f.chd !== 3) chips.push({ key: 'chd', text: f.chd === 1 ? T('仅含 CHD') : T('仅无 CHD') });
  for (const id of S.excluded) {
    const f2 = findFolder(id);
    chips.push({ key: 'ex:' + id, text: T('排除：') + (f2 ? folderLabel(f2) : id), warn: true });
  }
  if (S.q.trim()) chips.push({ key: 'q', text: T('搜索：') + S.q.trim() });
  return chips;
}

export function renderFilterChips() {
  const box = $('#filter-chips');
  const chips = activeFilterChips();
  let html = '';
  for (const c of chips) {
    html += `<span class="fchip${c.warn ? ' warn' : ''}">${esc(c.text)}<button data-chip="${esc(c.key)}">×</button></span>`;
  }
  box.innerHTML = html;
  box.querySelectorAll('[data-chip]').forEach((b) => b.addEventListener('click', () => {
    const k = b.dataset.chip;
    if (k.startsWith('ex:')) { toggleExclude(k.slice(3)); return; }
    if (k === 'q') { $('#search').value = ''; S.q = ''; $('.search-wrap').classList.remove('has-text'); }
    else if (k === 'mt') S.filters.mt = 15;
    else if (k === 'rt') S.filters.rt = 3;
    else if (k === 'ds') S.filters.ds = 7;
    else if (k === 'ct') S.filters.ct = 3;
    else if (k === 'me') S.filters.me = 3;
    else if (k === 'st') S.filters.st = 3;
    else if (k === 'chd') S.filters.chd = 3;
    renderFilterChips();
    bus.reloadList();
    bus.loadHero();
  }));
}

Object.assign(bus, {
  loadFolders, pollState, setFolder, persistSetting, renderFilterChips, toggleRail,
  applyConfigToUi, clampIconSize, syncQuickButtons, findFolder, revealActiveFolder, toggleExclude,
});

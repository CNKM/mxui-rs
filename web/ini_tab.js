/* ============================================================
   ini_tab.js - MAME options tab
   Renders every mame.ini key with a typed control (switch / number /
   path / text / select / vector) + Chinese description from INI_META,
   grouped into sub-tabs, with key/description search and dirty save.
   ============================================================ */
import { esc, api, apiPost } from './util.js';
import { T } from './i18n.js';
import { toast } from './ui.js';
import { closeCSelect, enhanceControls } from './ui_kit.js';
import { INI_META } from './ini_meta.js';

/* Unsaved mame.ini edits (key -> value) survive switching the settings tabs. */
const iniDraft = {};
let iniToken = 0;
const dirpickBound = new WeakSet(); // settings bodies that already got the .path-browse delegate
export function clearIniDraft() { for (const k of Object.keys(iniDraft)) delete iniDraft[k]; }

// returns the save function for the settings footer's single save button (or null when loading failed)
export async function renderIniTab(body) {
  const token = ++iniToken;
  closeCSelect();
  body.innerHTML = `<div style="display:flex;justify-content:center;padding:30px"><span class="spinner"></span></div>`;
  try {
    const ini = await api('/api/ini');
    if (token !== iniToken) return;
    if (!ini.exists) { body.innerHTML = `<div class="muted">${T('未找到 mame.ini（{path}）。请先在 MAME 目录生成配置（<span class="mono">mame.exe -createconfig</span>）。', { path: esc(ini.path) })}</div>`; return; }
    const META = INI_META || {};
    const TYPE_LABEL = { bool: T('开关'), num: T('数字'), path: T('路径'), text: T('文本'), enum: T('选择'), vec: T('多值') };
    const ctlHtml = (key, value) => {
      const m = META[key] || ['text', '', null];
      const t = m[0], ex = m[2] || {};
      if (t === 'bool') {
        const on = value === '1' || value === 'true';
        return `<label class="switch"><input type="checkbox" data-k="${esc(key)}" ${on ? 'checked' : ''}><i></i></label>`;
      }
      if (t === 'num') {
        const unit = ex.unit ? `<span class="unit">${esc(ex.unit)}</span>` : '';
        return `<div class="stepper" data-step="${ex.step || 1}" data-min="${ex.min ?? ''}" data-max="${ex.max ?? ''}"><button type="button" class="stp-btn" data-d="-1">−</button><input type="text" inputmode="decimal" data-k="${esc(key)}" value="${esc(value)}">${unit}<button type="button" class="stp-btn" data-d="1">+</button></div>`;
      }
      if (t === 'path') {
        return `<div class="ctl-path"><svg class="path-ico" viewBox="0 0 16 16"><path d="M1.8 4.2c0-.6.5-1.1 1.1-1.1h3l1.4 1.5h5.8c.6 0 1.1.5 1.1 1.1v6.1c0 .6-.5 1.1-1.1 1.1H2.9c-.6 0-1.1-.5-1.1-1.1z"/></svg><input type="text" spellcheck="false" data-k="${esc(key)}" value="${esc(value)}" placeholder="${T('多个路径用 ; 分隔')}"><button type="button" class="path-browse" title="${T('浏览文件夹…')}">${T('浏览')}</button></div>`;
      }
      if (t === 'enum') {
        const opts = (ex.o || []).slice();
        if (!opts.some(([v]) => v === value)) opts.unshift([value, value === '' ? T('(空)') : value]);
        return `<select data-k="${esc(key)}">${opts.map(([v, l]) => `<option value="${esc(v)}"${v === value ? ' selected' : ''}>${esc(l)}</option>`).join('')}</select>`;
      }
      if (t === 'vec') {
        const n = ex.n || 3;
        const parts = String(value || '').split(',').map((s) => s.trim());
        while (parts.length < n) parts.push('0');
        let h = `<div class="vec-ctl" data-k="${esc(key)}" data-step="${ex.step || 1}">`;
        for (let i = 0; i < n; i++) {
          if (i) h += `<span class="vec-sep">,</span>`;
          h += `<input type="text" inputmode="decimal" data-idx="${i}" value="${esc(parts[i] ?? '0')}">`;
        }
        return h + `</div>`;
      }
      return `<input type="text" data-k="${esc(key)}" value="${esc(value)}" spellcheck="false">`;
    };
    // sub-tabs: group the 41 mame.ini sections into a few readable buckets
    const GROUP_OF = (secName) => {
      const n = secName.toUpperCase();
      if (/SOUND|MIDI|PORTAUDIO/.test(n)) return 'audio';
      if (/INPUT/.test(n)) return 'input';
      if (/SEARCH PATH|OUTPUT DIRECTORY|STATE\/PLAYBACK/.test(n)) return 'path';
      if (/RENDER|SCREEN|VECTOR|VIDEO|FULL SCREEN|POST-PROCESSING|ARTWORK|ROTATION/.test(n)) return 'video';
      return 'system';
    };
    const COMMON_KEYS = ['rompath', 'samplepath', 'artpath', 'hashpath', 'nvram_directory', 'snapshot_directory', 'snapname', 'video', 'window', 'maximize', 'waitvsync', 'triplebuffer', 'syncrefresh', 'autoframeskip', 'frameskip', 'throttle', 'sleep', 'speed', 'autosave', 'skip_gameinfo', 'confirm_quit', 'ui', 'language', 'hlsl_enable', 'bgfx_backend', 'filter', 'prescale', 'keepaspect', 'unevenstretch', 'volume', 'samplerate', 'mouse', 'joystick', 'keyboard', 'multimouse', 'cheat', 'debug', 'oslog', 'log', 'autofire'];
    const TABS = [['common', T('常用')], ['video', T('显示')], ['audio', T('音频')], ['input', T('输入')], ['path', T('路径')], ['system', T('系统')], ['all', T('全部')]];
    const cnt = { common: 0, video: 0, audio: 0, input: 0, path: 0, system: 0, all: 0 };
    const items = [];
    for (const sec of ini.sections) {
      if (!sec.options.length) continue;
      const g = GROUP_OF(sec.name);
      const secItems = [];
      for (const o of sec.options) {
        const isCommon = COMMON_KEYS.includes(o.key);
        if (isCommon) cnt.common++;
        cnt[g]++; cnt.all++;
        // same two-column form rows as the other settings tabs: label column left, control left
        secItems.push(`<div class="form-row ini-item" data-key="${esc(o.key)}" data-type="${(META[o.key] || ['text'])[0]}" data-orig="${esc(o.value)}" data-group="${g}"${isCommon ? ' data-common="1"' : ''}>` +
          `<div class="fl"><div class="ini-name"><code>${esc(o.key)}</code><span class="ini-type">${TYPE_LABEL[(META[o.key] || ['text'])[0]] || T('文本')}</span></div><small class="ini-desc">${esc((META[o.key] || ['text', T('（暂无说明）')])[1] || '')}</small></div>` +
          `${ctlHtml(o.key, o.value)}</div>`);
      }
      items.push(`<div class="ini-section" data-sec="${esc(sec.name)}" data-group="${g}"><h4>${esc(sec.name)}<span class="ini-sec-n">${sec.options.length}</span></h4><div class="ini-grid">${secItems.join('')}</div></div>`);
    }
    let html = `<div class="ini-head" id="ini-head">` +
      `<div class="ini-tabs" id="ini-tabs">${TABS.map(([id, label]) => `<button class="ini-tab${id === 'common' ? ' active' : ''}" data-g="${id}">${label}<i>${cnt[id]}</i></button>`).join('')}</div>` +
      `<div class="ini-toolbar"><div class="ini-search"><svg viewBox="0 0 16 16"><circle cx="7" cy="7" r="4.6"/><path d="M10.5 10.5 14 14"/></svg><input id="ini-filter" placeholder="${T('在当前分类中搜索…')}"></div><span class="ini-count" id="ini-count"></span></div>` +
      `</div>` +
      `<div id="ini-list">${items.join('')}</div>` +
      `<div class="ini-empty hidden" id="ini-empty">${T('没有匹配的选项')}</div>`;
    body.innerHTML = html;
    enhanceControls(body);
    if (!dirpickBound.has(body)) {
      dirpickBound.add(body);
      body.addEventListener('click', (e) => {
        const b = e.target.closest('.path-browse');
        if (!b) return;
        const inp = b.closest('.ctl-path').querySelector('input');
        if (inp) openDirPicker(inp);
      });
    }
    const readItem = (it) => {
      const t = it.dataset.type;
      if (t === 'bool') return it.querySelector('input[type=checkbox]').checked ? '1' : '0';
      if (t === 'vec') return Array.from(it.querySelectorAll('.vec-ctl input')).map((x) => x.value.trim() || '0').join(',');
      if (t === 'enum') return it.querySelector('select').value;
      return it.querySelector('input[data-k]').value;
    };
    const setItem = (it, v) => {
      const t = it.dataset.type;
      if (t === 'bool') it.querySelector('input[type=checkbox]').checked = v === '1' || v === 'true';
      else if (t === 'vec') { const parts = String(v || '').split(','); it.querySelectorAll('.vec-ctl input').forEach((x, i) => { x.value = parts[i] ?? '0'; }); }
      else if (t === 'enum') it.querySelector('select').value = v;
      else it.querySelector('input[data-k]').value = v;
    };
    // restore unsaved edits from an earlier visit of this tab
    body.querySelectorAll('.ini-item').forEach((it) => {
      const k = it.dataset.key;
      if (Object.prototype.hasOwnProperty.call(iniDraft, k) && iniDraft[k] !== it.dataset.orig) { setItem(it, iniDraft[k]); it.classList.add('dirty'); }
    });
    const countEl = body.querySelector('#ini-count');
    const emptyEl = body.querySelector('#ini-empty');
    let iniTab = 'common';
    const applyIniView = () => {
      const q = body.querySelector('#ini-filter').value.trim().toLowerCase();
      const searching = q.length > 0;
      let visCount = 0, tabCount = 0;
      body.querySelectorAll('.ini-item').forEach((it) => {
        const inTab = iniTab === 'all' || it.dataset.group === iniTab || (iniTab === 'common' && it.dataset.common === '1');
        if (inTab) tabCount++;
        const desc = it.querySelector('.ini-desc');
        const hit = !searching || it.dataset.key.toLowerCase().includes(q) || (desc ? desc.textContent : '').toLowerCase().includes(q);
        const vis = inTab && hit;
        it.classList.toggle('hidden', !vis);
        if (vis) visCount++;
      });
      body.querySelectorAll('.ini-section').forEach((s) => {
        const vis = Array.from(s.querySelectorAll('.ini-item')).some((x) => !x.classList.contains('hidden'));
        s.style.display = vis ? '' : 'none';
      });
      countEl.textContent = searching ? `${T('匹配')} ${visCount} / ${tabCount} ${T('项')}` : `${tabCount} ${T('项')}`;
      emptyEl.classList.toggle('hidden', visCount > 0);
    };
    applyIniView();
    body.querySelectorAll('#ini-tabs .ini-tab').forEach((b) => b.addEventListener('click', () => {
      iniTab = b.dataset.g;
      body.querySelectorAll('#ini-tabs .ini-tab').forEach((x) => x.classList.toggle('active', x === b));
      closeCSelect();
      body.scrollTop = 0;
      applyIniView();
    }));
    body.querySelector('#ini-filter').addEventListener('input', applyIniView);
    body.querySelectorAll('.ini-item').forEach((it) => {
      const mark = () => {
        const v = readItem(it);
        const dirty = v !== it.dataset.orig;
        it.classList.toggle('dirty', dirty);
        if (dirty) iniDraft[it.dataset.key] = v; else delete iniDraft[it.dataset.key];
      };
      it.addEventListener('input', mark);
      it.addEventListener('change', mark);
      it.querySelectorAll('.stp-btn').forEach((b) => b.addEventListener('click', () => {
        const stp = b.closest('.stepper');
        const inp = stp.querySelector('input');
        const step = parseFloat(stp.dataset.step) || 1;
        const min = stp.dataset.min !== '' ? parseFloat(stp.dataset.min) : -Infinity;
        const max = stp.dataset.max !== '' ? parseFloat(stp.dataset.max) : Infinity;
        const cur = parseFloat(inp.value);
        let v = (isNaN(cur) ? 0 : cur) + Number(b.dataset.d) * step;
        v = Math.max(min, Math.min(max, v));
        v = Math.round(v * 1e6) / 1e6;
        inp.value = String(v);
        mark();
      }));
    });
    // Called by the settings footer's single save button while this tab is active.
    return async () => {
      const updates = {};
      body.querySelectorAll('.ini-item.dirty').forEach((it) => { updates[it.dataset.key] = readItem(it); });
      if (!Object.keys(updates).length) { toast(T('没有修改'), '', ''); return; }
      try {
        const r = await apiPost('/api/ini', { updates });
        toast(T('mame.ini 已保存'), `${T('修改')} ${r.changed} ${T('项，原文件备份为 mame.ini.mxui-rs.bak')}`, 'ok');
        body.querySelectorAll('.ini-item.dirty').forEach((it) => { it.classList.remove('dirty'); it.dataset.orig = readItem(it); });
        for (const k of Object.keys(updates)) delete iniDraft[k];
      } catch (e) { toast(T('保存失败'), e.message, 'err'); }
    };
  } catch (e) { body.innerHTML = `<div class="muted">${T('读取 mame.ini 失败：')}${esc(e.message)}</div>`; }
  return null;
}

/* ---------------- folder picker (mame.ini path options + MAME directory setting) ----------------
   Browsers cannot read an arbitrary folder path from a file dialog, so the directory listing comes
   from the local server (/api/fs). Picking fills the input: replaces its value, or appends with ';'
   when the option takes a path list (rompath, samplepath, ...) or already holds several entries. */
export function openDirPicker(inp) {
  const key = (inp.dataset && inp.dataset.k) || '';
  const multi = /path$/i.test(key) || inp.value.includes(';');
  const ov = document.createElement('div');
  ov.className = 'dirpick';
  ov.innerHTML = `<div class="dirpick-box" role="dialog" aria-label="${T('选择文件夹')}">
    <div class="dirpick-head"><b>${T('选择文件夹')}</b><span class="dirpick-key muted">${esc(key)}</span><button type="button" class="dirpick-x" aria-label="${T('关闭')}">✕</button></div>
    <div class="dirpick-bar"><button type="button" class="btn ghost dirpick-up" title="${T('上一级')}">${T('↑ 上一级')}</button><input class="dirpick-path" type="text" spellcheck="false" placeholder="${T('输入或粘贴路径后回车')}"></div>
    <div class="dirpick-roots"></div>
    <div class="dirpick-list"></div>
    <div class="dirpick-foot"><span class="dirpick-sel muted"></span><button type="button" class="btn ghost dirpick-cancel">${T('取消')}</button><button type="button" class="btn primary dirpick-ok">${T('选择此文件夹')}</button></div>
  </div>`;
  document.body.appendChild(ov);
  const q = (s) => ov.querySelector(s);
  const pathInp = q('.dirpick-path'), listEl = q('.dirpick-list'), rootsEl = q('.dirpick-roots'), selEl = q('.dirpick-sel'), upBtn = q('.dirpick-up');
  let cur = '';
  const onKey = (e) => { if (e.key === 'Escape') { e.stopPropagation(); e.preventDefault(); close(); } };
  const close = () => { ov.remove(); document.removeEventListener('keydown', onKey, true); };
  document.addEventListener('keydown', onKey, true);
  ov.addEventListener('mousedown', (e) => { if (e.target === ov) close(); });
  q('.dirpick-x').addEventListener('click', close);
  q('.dirpick-cancel').addEventListener('click', close);
  const load = async (p) => {
    listEl.innerHTML = `<div class="dirpick-msg muted">${T('读取中…')}</div>`;
    try {
      const r = await api('/api/fs?path=' + encodeURIComponent(p || ''));
      cur = r.path; pathInp.value = cur;
      selEl.innerHTML = esc(cur) + (r.mame ? ` <em class="dirpick-mame">${T('含 mame.exe')}</em>` : '');
      upBtn.disabled = !r.parent; upBtn.dataset.parent = r.parent || '';
      rootsEl.innerHTML = (r.roots || []).map((x) => `<button type="button" class="dirpick-root${x.path === cur ? ' active' : ''}" data-p="${esc(x.path)}">${esc(x.name)}</button>`).join('');
      listEl.innerHTML = (r.dirs && r.dirs.length)
        ? r.dirs.map((d) => `<button type="button" class="dirpick-dir" data-p="${esc(d.path)}"><svg viewBox="0 0 16 16"><path d="M1.8 4.2c0-.6.5-1.1 1.1-1.1h3l1.4 1.5h5.8c.6 0 1.1.5 1.1 1.1v6.1c0 .6-.5 1.1-1.1 1.1H2.9c-.6 0-1.1-.5-1.1-1.1z"/></svg><span>${esc(d.name)}</span>${d.mame ? '<em class="dirpick-mame">MAME</em>' : ''}</button>`).join('')
        : `<div class="dirpick-msg muted">${T('（没有子文件夹）')}</div>`;
    } catch (e) {
      listEl.innerHTML = `<div class="dirpick-msg err">${T('读取失败：')}${esc(e.message)}</div>`;
    }
  };
  rootsEl.addEventListener('click', (e) => { const b = e.target.closest('.dirpick-root'); if (b) load(b.dataset.p); });
  listEl.addEventListener('click', (e) => { const b = e.target.closest('.dirpick-dir'); if (b) load(b.dataset.p); });
  upBtn.addEventListener('click', () => { if (upBtn.dataset.parent) load(upBtn.dataset.parent); });
  pathInp.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); load(pathInp.value.trim()); } });
  q('.dirpick-ok').addEventListener('click', () => {
    if (!cur) return;
    const v = inp.value.trim();
    if (!v) inp.value = cur;
    else if (multi) {
      const parts = v.split(';').map((s) => s.trim()).filter(Boolean);
      if (!parts.some((x) => x.toLowerCase() === cur.toLowerCase())) parts.push(cur);
      inp.value = parts.join(';');
    } else inp.value = cur;
    inp.dispatchEvent(new Event('input', { bubbles: true }));
    close();
    inp.focus();
  });
  load((inp.value || '').split(';').map((s) => s.trim()).filter(Boolean).pop() || '');
};

/* ---------------- file picker (游戏名称列表) ----------------
   Same look as the folder picker, but also lists files matching the extension filter from
   /api/fs?files=<ext>. Clicking a file fills the input with its full path. */
export function openFilePicker(inp, exts) {
  const spec = exts || 'lst';
  const ov = document.createElement('div');
  ov.className = 'dirpick';
  ov.innerHTML = `<div class="dirpick-box" role="dialog" aria-label="${T('选择文件')}">
    <div class="dirpick-head"><b>${T('选择文件')}</b><span class="dirpick-key muted">${esc(spec)}</span><button type="button" class="dirpick-x" aria-label="${T('关闭')}">✕</button></div>
    <div class="dirpick-bar"><button type="button" class="btn ghost dirpick-up" title="${T('上一级')}">${T('↑ 上一级')}</button><input class="dirpick-path" type="text" spellcheck="false" placeholder="${T('输入或粘贴路径后回车')}"></div>
    <div class="dirpick-roots"></div>
    <div class="dirpick-list"></div>
    <div class="dirpick-foot"><span class="dirpick-sel muted"></span><button type="button" class="btn ghost dirpick-cancel">${T('取消')}</button></div>
  </div>`;
  document.body.appendChild(ov);
  const q = (s) => ov.querySelector(s);
  const pathInp = q('.dirpick-path'), listEl = q('.dirpick-list'), rootsEl = q('.dirpick-roots'), selEl = q('.dirpick-sel'), upBtn = q('.dirpick-up');
  let cur = '';
  const onKey = (e) => { if (e.key === 'Escape') { e.stopPropagation(); e.preventDefault(); close(); } };
  const close = () => { ov.remove(); document.removeEventListener('keydown', onKey, true); };
  document.addEventListener('keydown', onKey, true);
  ov.addEventListener('mousedown', (e) => { if (e.target === ov) close(); });
  q('.dirpick-x').addEventListener('click', close);
  q('.dirpick-cancel').addEventListener('click', close);
  const load = async (p) => {
    listEl.innerHTML = `<div class="dirpick-msg muted">${T('读取中…')}</div>`;
    try {
      const r = await api('/api/fs?path=' + encodeURIComponent(p || '') + '&files=' + encodeURIComponent(spec));
      cur = r.path; pathInp.value = cur;
      selEl.textContent = cur;
      upBtn.disabled = !r.parent; upBtn.dataset.parent = r.parent || '';
      rootsEl.innerHTML = (r.roots || []).map((x) => `<button type="button" class="dirpick-root${x.path === cur ? ' active' : ''}" data-p="${esc(x.path)}">${esc(x.name)}</button>`).join('');
      const dirsHtml = (r.dirs || []).map((d) => `<button type="button" class="dirpick-dir" data-p="${esc(d.path)}"><svg viewBox="0 0 16 16"><path d="M1.8 4.2c0-.6.5-1.1 1.1-1.1h3l1.4 1.5h5.8c.6 0 1.1.5 1.1 1.1v6.1c0 .6-.5 1.1-1.1 1.1H2.9c-.6 0-1.1-.5-1.1-1.1z"/></svg><span>${esc(d.name)}</span>${d.mame ? '<em class="dirpick-mame">MAME</em>' : ''}</button>`).join('');
      const filesHtml = (r.files || []).map((f) => `<button type="button" class="dirpick-dir dirpick-file" data-f="${esc(f.path)}"><span>${esc(f.name)}</span><em class="dirpick-mame">${Math.max(1, Math.round((f.size || 0) / 1024))} KB</em></button>`).join('');
      listEl.innerHTML = (dirsHtml || filesHtml) ? dirsHtml + filesHtml : `<div class="dirpick-msg muted">${T('（没有匹配的文件）')}</div>`;
    } catch (e) {
      listEl.innerHTML = `<div class="dirpick-msg err">${T('读取失败：')}${esc(e.message)}</div>`;
    }
  };
  rootsEl.addEventListener('click', (e) => { const b = e.target.closest('.dirpick-root'); if (b) load(b.dataset.p); });
  listEl.addEventListener('click', (e) => {
    const f = e.target.closest('.dirpick-file');
    if (f) {
      inp.value = f.dataset.f;
      inp.dispatchEvent(new Event('input', { bubbles: true }));
      close();
      inp.focus();
      return;
    }
    const b = e.target.closest('.dirpick-dir');
    if (b) load(b.dataset.p);
  });
  upBtn.addEventListener('click', () => { if (upBtn.dataset.parent) load(upBtn.dataset.parent); });
  pathInp.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); load(pathInp.value.trim()); } });
  load('');
};

/* ============================================================
   ui_kit.js - reusable UI pieces shared by the shell and modals
   - enhanceSelect(): native <select> -> glass button + portal menu
   - enhanceNumber(): native number input -> custom stepper
   - enhanceControls(root): upgrade every control under root
   - boot modal: startup waiting overlay driven by /api/state
   ============================================================ */

/* ---------------- custom controls: select dropdown + number stepper ---------------- */
let openCSelect = null;
function closeCSelect() {
  if (!openCSelect) return;
  const w = openCSelect; openCSelect = null;
  w.classList.remove('open');
  if (w._menu && w._menu.parentNode) w._menu.parentNode.removeChild(w._menu);
  w._menu = null;
}
document.addEventListener('mousedown', (e) => {
  if (openCSelect && !openCSelect.contains(e.target) && !(openCSelect._menu && openCSelect._menu.contains(e.target))) closeCSelect();
}, true);
window.addEventListener('resize', closeCSelect);
window.addEventListener('blur', closeCSelect);

// upgrades a native <select> into a styled dropdown (the native select stays as the value holder
// so existing .value / change listeners keep working)
function enhanceSelect(sel) {
  if (!sel || sel.dataset.enh) return;
  sel.dataset.enh = '1';
  const wrap = document.createElement('div');
  wrap.className = 'cselect';
  const btn = document.createElement('button');
  btn.type = 'button'; btn.className = 'cs-btn';
  btn.innerHTML = '<span class="cs-text"></span><svg class="cs-caret" viewBox="0 0 12 12" aria-hidden="true"><path d="M2.6 4.4 6 7.8l3.4-3.4"/></svg>';
  wrap.appendChild(btn);
  sel.parentNode.insertBefore(wrap, sel.nextSibling);
  sel.classList.add('native-hidden');
  const sw = sel.closest('.select-wrap'); if (sw) sw.classList.add('enh');
  const textEl = btn.querySelector('.cs-text');
  const sync = () => { const o = sel.options[sel.selectedIndex]; textEl.textContent = o ? o.textContent : ''; };
  const proto = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value');
  Object.defineProperty(sel, 'value', {
    configurable: true,
    get() { return proto.get.call(this); },
    set(v) { proto.set.call(this, v); sync(); },
  });
  wrap._sync = sync;
  sync();
  btn.addEventListener('click', (e) => {
    e.stopPropagation();
    if (openCSelect === wrap) { closeCSelect(); return; }
    closeCSelect();
    const menu = document.createElement('div');
    menu.className = 'cs-menu';
    Array.from(sel.options).forEach((o) => {
      const it = document.createElement('button');
      it.type = 'button';
      it.className = 'cs-opt' + (o.value === sel.value ? ' sel' : '');
      it.textContent = o.textContent;
      it.addEventListener('click', (ev) => {
        ev.stopPropagation();
        const changed = sel.value !== o.value;
        sel.value = o.value;
        closeCSelect();
        btn.focus();
        if (changed) sel.dispatchEvent(new Event('change', { bubbles: true }));
      });
      menu.appendChild(it);
    });
    document.body.appendChild(menu);
    const r = btn.getBoundingClientRect();
    menu.style.minWidth = Math.max(r.width, 150) + 'px';
    const mw = menu.offsetWidth, mh = menu.offsetHeight;
    const left = Math.min(r.left, window.innerWidth - mw - 8);
    let top = r.bottom + 6;
    if (top + mh > window.innerHeight - 8) top = Math.max(8, r.top - mh - 6);
    menu.style.left = Math.max(8, left) + 'px';
    menu.style.top = top + 'px';
    wrap.classList.add('open');
    wrap._menu = menu;
    openCSelect = wrap;
    const cur = menu.querySelector('.cs-opt.sel');
    if (cur) cur.scrollIntoView({ block: 'nearest' });
  });
  btn.addEventListener('keydown', (e) => {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const i = sel.selectedIndex, n = sel.options.length;
    if (!n) return;
    const j = Math.max(0, Math.min(n - 1, i + (e.key === 'ArrowDown' ? 1 : -1)));
    if (j !== i) { sel.value = sel.options[j].value; sel.dispatchEvent(new Event('change', { bubbles: true })); }
  });
}

function enhanceNumber(inp) {
  if (!inp || inp.dataset.enh) return;
  inp.dataset.enh = '1';
  const wrap = document.createElement('div');
  wrap.className = 'stepper';
  inp.parentNode.insertBefore(wrap, inp);
  wrap.appendChild(inp);
  const mk = (d, txt) => { const b = document.createElement('button'); b.type = 'button'; b.className = 'stp-btn'; b.dataset.d = d; b.textContent = txt; return b; };
  const minus = mk('-1', '−'), plus = mk('1', '+');
  wrap.insertBefore(minus, inp);
  wrap.appendChild(plus);
  const step = parseFloat(inp.getAttribute('step')) || 1;
  const min = inp.min !== '' ? parseFloat(inp.min) : -Infinity;
  const max = inp.max !== '' ? parseFloat(inp.max) : Infinity;
  const bump = (dir) => {
    const cur = parseFloat(inp.value);
    let v = (isNaN(cur) ? 0 : cur) + dir * step;
    v = Math.max(min, Math.min(max, v));
    v = Math.round(v * 1e6) / 1e6;
    inp.value = String(v);
    inp.dispatchEvent(new Event('input', { bubbles: true }));
  };
  minus.addEventListener('click', () => bump(-1));
  plus.addEventListener('click', () => bump(1));
  inp.addEventListener('wheel', (e) => { if (document.activeElement === inp) { e.preventDefault(); bump(e.deltaY < 0 ? 1 : -1); } }, { passive: false });
}

function enhanceControls(root) {
  const r = root || document;
  r.querySelectorAll('select:not([data-enh])').forEach(enhanceSelect);
  r.querySelectorAll('input[type=number]:not([data-enh])').forEach(enhanceNumber);
}

/* ---------------- startup waiting modal ---------------- */
let bootEl = null, bootDone = false;
function bootModal() {
  if (bootEl) return bootEl;
  bootEl = document.createElement('div');
  bootEl.id = 'boot-modal';
  bootEl.innerHTML = `<div class="boot-card">
    <div class="boot-head"><div class="boot-orb">M</div><div><div class="boot-title" id="boot-title">正在准备游戏库</div><div class="boot-sub" id="boot-sub">正在连接后端…</div></div></div>
    <div class="boot-stage"><span id="boot-stage">初始化</span><span class="bs-pct" id="boot-pct"></span></div>
    <div class="boot-bar" id="boot-bar"><i id="boot-fill"></i></div>
    <p class="boot-note" id="boot-note">首次启动会读取 MAME 机台列表并扫描 ROM（校验 CRC），可能需要几分钟；完成后会自动进入主界面。</p>
    <div class="boot-actions" id="boot-actions"></div>
  </div>`;
  document.body.appendChild(bootEl);
  return bootEl;
}
function hideBootModal() {
  if (!bootEl) return;
  const el = bootEl; bootEl = null; bootDone = true;
  el.classList.add('gone');
  setTimeout(() => el.remove(), 340);
}
function bootPickMameDir() {
  const tmp = document.createElement('input');
  tmp.type = 'text'; tmp.style.display = 'none'; document.body.appendChild(tmp);
  tmp.addEventListener('input', async () => {
    const dir = tmp.value.trim();
    tmp.remove();
    if (!dir) return;
    try {
      const cfg = await (await fetch('/api/settings')).json();
      cfg.mame_dir = dir;
      const r = await api('/api/settings', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(cfg) });
      if (r.ok) { toast('MAME 目录已设置', dir, 'ok'); bootDone = false; pollState(); }
    } catch (e) { toast('设置失败', e.message, 'err'); }
  });
  openDirPicker(tmp);
}
function bindBootActions(actions) {
  actions.querySelector('#boot-open-set').addEventListener('click', () => { hideBootModal(); openSettings('paths'); });
  const retry = actions.querySelector('#boot-retry');
  if (retry) retry.addEventListener('click', () => { bootDone = false; bootModal(); pollState(); });
  const pick = actions.querySelector('#boot-pick');
  if (pick) pick.addEventListener('click', bootPickMameDir);
}
function updateBootModal(st, prog) {
  if (bootDone) return;
  const el = bootModal();
  const busy = !!st.busy;
  const noMame = !st.mame_exe_exists;
  const active = prog && prog.stage && prog.stage !== 'idle';
  const $ = (s) => el.querySelector(s);
  if (!busy && !noMame && st.machine_count > 0) { hideBootModal(); return; }
  const actions = $('#boot-actions'), bar = $('#boot-bar'), fill = $('#boot-fill');
  actions.innerHTML = '';
  if (!busy && noMame) {
    $('#boot-title').textContent = '首次使用：请选择 MAME 目录';
    $('#boot-sub').textContent = '还没有配置 MAME';
    $('#boot-stage').textContent = '等待配置';
    $('#boot-pct').textContent = '';
    bar.classList.remove('indet'); fill.style.width = '0%';
    $('#boot-note').textContent = '点「选择 MAME 目录…」指定包含 mame.exe / mame.ini / roms 的文件夹；保存后会自动扫描并建立机台库（约 2–3 分钟）。也可以稍后在「设置 → 路径」里修改。';
    actions.innerHTML = `<button class="btn ghost" id="boot-open-set">手动设置</button><button class="btn primary" id="boot-pick">选择 MAME 目录…</button><button class="btn ghost" id="boot-retry">重试</button>`;
    bindBootActions(actions);
    return;
  }
  $('#boot-title').textContent = '正在准备游戏库';
  $('#boot-sub').textContent = (st.build ? 'MAME ' + st.build.split(' ')[0] : 'MAME —') + (st.machine_count ? ` · 已载入 ${fmtNum(st.machine_count)} 台` : '');
  if (active) {
    $('#boot-stage').textContent = STAGE_LABEL[prog.stage] || prog.stage;
    if (prog.total > 0) {
      const pct = Math.min(100, Math.round((prog.cur / prog.total) * 100));
      bar.classList.remove('indet');
      fill.style.width = pct + '%';
      $('#boot-pct').textContent = `${fmtNum(prog.cur)} / ${fmtNum(prog.total)} · ${pct}%`;
    } else {
      bar.classList.add('indet');
      $('#boot-pct').textContent = prog.cur > 0 ? `${fmtNum(prog.cur)} 台` : '';
    }
  } else {
    $('#boot-stage').textContent = busy ? '后台处理中…' : '载入中…';
    bar.classList.add('indet');
    $('#boot-pct').textContent = '';
  }
  $('#boot-note').textContent = '首次启动会读取 MAME 机台列表并扫描 ROM（校验 CRC），可能需要几分钟；完成后会自动进入主界面。';
}

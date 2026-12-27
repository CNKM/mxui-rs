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

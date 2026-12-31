/* right-click menu on list rows / grid cards / the details panel: copy ROM name, copy the ROM
   zip path, reveal the ROM in Explorer and copy the exact launch command line */
import { esc, api, apiPost, copyText } from './util.js';
import { T } from './i18n.js';
import { S } from './state.js';
import { toast } from './ui.js';
import { selectMachine } from './detail.js';

const menuUi = { el: null, name: '', info: null, seq: 0 };
const NO_ROM = '未找到 ROM 文件（rompath 里没有这个机台的 zip）';

export function closeContextMenu() {
  if (menuUi.el) {
    menuUi.el.remove();
    menuUi.el = null;
  }
  menuUi.name = '';
  menuUi.info = null;
  menuUi.seq++;
}

async function copyToClipboard(text, okTitle, okMsg) {
  if (await copyText(text)) toast(T(okTitle), okMsg || '', 'ok');
  else toast(T('复制失败'), '', 'err');
}

function showContextMenu(name, x, y) {
  closeContextMenu();
  const seq = ++menuUi.seq;
  menuUi.name = name;
  const el = document.createElement('div');
  el.className = 'ctx-menu';
  el.setAttribute('role', 'menu');
  el.innerHTML = `
    <div class="ctx-title mono">${esc(name)}</div>
    <button type="button" class="ctx-item" role="menuitem" data-act="name">${T('复制 ROM 名')}</button>
    <button type="button" class="ctx-item" role="menuitem" data-act="path" disabled>${T('复制完整路径')}</button>
    <button type="button" class="ctx-item" role="menuitem" data-act="reveal" disabled>${T('打开 ROM 所在目录')}</button>
    <button type="button" class="ctx-item" role="menuitem" data-act="cmd" disabled>${T('复制启动命令')}</button>`;
  el.style.left = '-9999px';
  el.style.top = '0';
  document.body.appendChild(el);
  menuUi.el = el;
  const r = el.getBoundingClientRect();
  const pad = 8;
  el.style.left = Math.max(pad, Math.min(x, window.innerWidth - r.width - pad)) + 'px';
  el.style.top = Math.max(pad, Math.min(y, window.innerHeight - r.height - pad)) + 'px';

  const setEnabled = (act, on, tip) => {
    const b = el.querySelector(`[data-act="${act}"]`);
    if (!b) return;
    b.disabled = !on;
    if (tip) b.title = tip;
  };
  el.addEventListener('click', async (e) => {
    const b = e.target.closest('.ctx-item');
    if (!b || b.disabled) return;
    const act = b.dataset.act;
    if (act === 'name') {
      closeContextMenu();
      await copyToClipboard(name, '已复制 ROM 名', name);
      return;
    }
    const info = menuUi.info;
    if (!info) return;
    if (act === 'path') {
      closeContextMenu();
      await copyToClipboard(info.game_file || '', '已复制路径', info.game_file || '');
    } else if (act === 'cmd') {
      closeContextMenu();
      await copyToClipboard(info.command || '', '已复制启动命令', info.command || '');
    } else if (act === 'reveal') {
      closeContextMenu();
      try {
        const res = await apiPost('/api/reveal-rom', { name });
        toast(T('已打开 ROM 所在目录'), (res && res.path) || '', 'ok');
      } catch (err) {
        toast(T('打开目录失败'), (err && err.message) || '', 'err');
      }
    }
  });

  // the ROM path / launch command come from the backend: enable those items once they arrive
  api('/api/game/' + encodeURIComponent(name) + '/launch')
    .then((info) => {
      if (seq !== menuUi.seq || !menuUi.el) return;
      menuUi.info = info;
      const hasRom = !!(info && info.game_file);
      const missing = T(NO_ROM);
      setEnabled('path', hasRom, hasRom ? info.game_file : missing);
      setEnabled('reveal', hasRom, hasRom ? info.game_file : missing);
      const cmd = (info && info.command) || '';
      setEnabled('cmd', !!cmd, cmd);
    })
    .catch(() => { /* keep them disabled; copying the ROM name still works */ });
}

document.addEventListener('contextmenu', (e) => {
  const t = e.target;
  if (!t || !t.closest) return;
  // inputs and the lightbox image keep the native browser menu
  if (t.closest('input, textarea, [contenteditable="true"], #lightbox-img, #modal-root')) return;
  const host = t.closest('#list-items .row, #list-items .gcard');
  if (host) {
    const name = host.dataset.name;
    if (!name) return;
    e.preventDefault();
    if (S.selected !== name) selectMachine(name); // right-click also selects, like Explorer
    showContextMenu(name, e.clientX, e.clientY);
    return;
  }
  if (t.closest('#detail') && S.detail && S.detail.name) {
    e.preventDefault();
    showContextMenu(S.detail.name, e.clientX, e.clientY);
  }
});
document.addEventListener('mousedown', (e) => {
  if (menuUi.el && !menuUi.el.contains(e.target)) closeContextMenu();
}, true);
document.addEventListener('keydown', (e) => {
  if (menuUi.el && e.key === 'Escape') {
    e.preventDefault();
    e.stopPropagation();
    closeContextMenu();
  }
}, true);
document.addEventListener('scroll', () => closeContextMenu(), true);
window.addEventListener('blur', closeContextMenu);
window.addEventListener('resize', closeContextMenu);

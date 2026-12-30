/* ui.js - UI primitives shared by every feature module: toast, modal stack, theme. */
import { $, esc } from './util.js';
import { UI } from './state.js';
import { closeCSelect, enhanceControls } from './ui_kit.js';

/* ---------------- toast ---------------- */
export function toast(title, msg = '', type = '') {
  const root = $('#toast-root');
  const el = document.createElement('div');
  el.className = 'toast ' + type;
  const icon = type === 'ok' ? '✓' : type === 'err' ? '✕' : 'ℹ';
  el.innerHTML = `<div class="ti">${icon}</div><div style="min-width:0"><b>${esc(title)}</b>${msg ? `<small>${esc(msg)}</small>` : ''}</div>`;
  root.appendChild(el);
  setTimeout(() => { el.style.transition = 'opacity .3s, transform .3s'; el.style.opacity = '0'; el.style.transform = 'translateY(6px)'; setTimeout(() => el.remove(), 320); }, type === 'err' ? 7000 : 3600);
}

/* ---------------- modal stack ---------------- */
export function openModal(html, { onClose = null, cls = '' } = {}) {
  const root = $('#modal-root');
  const back = document.createElement('div');
  back.className = 'modal-backdrop';
  back.innerHTML = `<div class="modal glass ${cls}">${html}</div>`;
  back.addEventListener('mousedown', (e) => { if (e.target === back) closeModal(); });
  root.appendChild(back);
  back._onClose = onClose;
  enhanceControls(back);
  return back;
}
export function closeModal(force = false) {
  if (UI.modalLocked && !force) return;
  closeCSelect();
  const root = $('#modal-root');
  const last = root.lastElementChild;
  if (!last) return;
  if (last._onClose) try { last._onClose(); } catch { /* ignore */ }
  last.remove();
}
// any element with data-modal-close closes the top modal (replaces inline onclick="closeModal()")
document.addEventListener('click', (e) => {
  const b = e.target.closest ? e.target.closest('[data-modal-close]') : null;
  if (b) { e.preventDefault(); closeModal(); }
});

/* ---------------- theme ---------------- */
function hexA(hex, a) {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255},${(n >> 8) & 255},${n & 255},${a})`;
}
export function applyTheme(theme) {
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

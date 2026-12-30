/* progress.js - shared "long running background job" modal (ROM audit, game names import).
   Owns the modal skeleton, the progress bar, the modal lock and the seen/done bookkeeping;
   callers only describe the wording and what to show when the job ends. */
import { $, esc } from './util.js';
import { T } from './i18n.js';
import { UI } from './state.js';
import { openModal, closeModal } from './ui.js';

export function createProgressModal(cfg) {
  const st = { open: false, seen: false, done: false, t0: 0 };
  const id = (name) => `#${cfg.prefix}-${name}`;

  const setBar = (pct) => {
    const bar = $(id('bar')), fill = $(id('fill'));
    if (!bar || !fill) return;
    if (pct == null) { bar.classList.add('indet'); fill.style.width = '0%'; return; }
    bar.classList.remove('indet');
    fill.style.width = pct + '%';
  };
  const showResult = (title, bodyHtml) => {
    const res = $(id('result'));
    if (!res) return;
    res.innerHTML = `<div class="ar-title">${title}</div>${bodyHtml}`;
    res.classList.remove('hidden');
  };
  const unlock = () => {
    UI.modalLocked = false;
    const btn = $(id('close'));
    if (btn) { btn.disabled = false; btn.textContent = T('关闭'); }
  };
  const fail = (msg) => {
    st.seen = true; st.done = true;
    setBar(0);
    const stageEl = $(id('stage')), pctEl = $(id('pct'));
    if (stageEl) stageEl.textContent = cfg.errorTitle;
    if (pctEl) pctEl.textContent = '';
    showResult(cfg.errorTitle, `<div class="ar-note">${esc(msg || T('未知错误'))}</div>`);
    unlock();
  };

  function open() {
    if ($('#modal-root').lastElementChild) closeModal(true);
    const html = `
    <div class="modal-head"><h3>${cfg.title}</h3></div>
    <div class="modal-body">
      <div class="boot-stage"><span id="${cfg.prefix}-stage">${cfg.busyText}</span><span class="bs-pct" id="${cfg.prefix}-pct"></span></div>
      <div class="boot-bar indet" id="${cfg.prefix}-bar"><i id="${cfg.prefix}-fill"></i></div>
      <div class="audit-result hidden" id="${cfg.prefix}-result"></div>
    </div>
    <div class="modal-foot"><button class="btn primary" id="${cfg.prefix}-close" disabled>${cfg.busyCloseText}</button></div>`;
    st.open = true; st.seen = false; st.done = false; st.t0 = Date.now();
    UI.modalLocked = true; // stay open until the result is on screen
    const m = openModal(html, { cls: 'audit-modal', onClose: () => { st.open = false; UI.modalLocked = false; } });
    m.querySelector(id('close')).addEventListener('click', () => closeModal());
  }

  function update(state, prog) {
    if (!st.open) return;
    const stageEl = $(id('stage'));
    if (!stageEl) return;
    const p = prog || {};
    const pctEl = $(id('pct'));
    const res = $(id('result'));
    if (cfg.errorStages.includes(p.stage)) { fail(p.msg); return; }
    const ui = { stageEl, pctEl, res, setBar, showResult, unlock };
    if (cfg.onStage(st, p, ui)) return; // the job is still running (or the caller is still waiting)
    if (!st.seen && cfg.waitFor && cfg.waitFor(state, p, st)) return;
    if (st.done) return;
    st.done = true;
    setBar(100);
    pctEl.textContent = '';
    cfg.onFinish(state, ui);
  }

  return { open, update, fail, unlock, state: st };
}

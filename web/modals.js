'use strict';
/* ROM audit dialog and the frameless window chrome */
/* ---------------- 校验 ROM 弹窗 ---------------- */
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
  UI.auditUi.open = true; UI.auditUi.seen = false; UI.auditUi.done = false; UI.auditUi.t0 = Date.now();
  UI.modalLocked = true; // stay open until the result is on screen
  const m = openModal(html, { cls: 'audit-modal', onClose: () => { UI.auditUi.open = false; UI.modalLocked = false; } });
  m.querySelector('#audit-close').addEventListener('click', () => closeModal());
}
function unlockAudit() {
  UI.modalLocked = false;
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
  if (!UI.auditUi.open) return;
  const stageEl = $('#audit-stage');
  if (!stageEl) return;
  const bar = $('#audit-bar'), fill = $('#audit-fill'), pctEl = $('#audit-pct'), res = $('#audit-result');
  if (prog && (prog.stage === 'error' || prog.stage === 'audit-error')) {
    // the audit failed: show the reason, never pretend it finished with the old summary
    UI.auditUi.seen = true; UI.auditUi.done = true;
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
    UI.auditUi.seen = true;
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
  if (!UI.auditUi.seen && Date.now() - UI.auditUi.t0 < 1500) return; // 等后台把进度挂上来
  if (UI.auditUi.done) return;
  UI.auditUi.done = true;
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

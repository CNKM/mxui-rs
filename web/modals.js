/* ROM audit dialog and the frameless window chrome */
import { $, esc, fmtNum, apiPost } from './util.js';
import { T } from './i18n.js';
import { S } from './state.js';
import { toast } from './ui.js';
import { pollState, STAGE_LABEL } from './app.js';
import { onState } from './hooks.js';
import { createProgressModal } from './progress.js';

/* ---------------- 校验 ROM 弹窗 ---------------- */
const auditUi = { auditAt: undefined };
const auditModal = createProgressModal({
  prefix: 'audit',
  title: T('校验 ROM'),
  busyText: T('正在启动校验…'),
  busyCloseText: T('校验中…'),
  errorTitle: T('校验失败'),
  errorStages: ['error', 'audit-error'],
  onStage(st, p, ui) {
    const active = p.stage && p.stage !== 'idle';
    if (!active) return false;
    st.seen = true;
    ui.res.classList.add('hidden');
    ui.stageEl.textContent = STAGE_LABEL[p.stage] || p.stage;
    if (p.total > 0) {
      const pct = Math.min(100, Math.round((p.cur / p.total) * 100));
      ui.setBar(pct);
      ui.pctEl.textContent = `${fmtNum(p.cur)} / ${fmtNum(p.total)} · ${pct}%`;
    } else {
      ui.setBar(null);
      ui.pctEl.textContent = p.cur > 0 ? `${fmtNum(p.cur)} ${T('台')}` : '';
    }
    return true;
  },
  // 等后台把进度挂上来
  waitFor: (state, p, st) => !st.seen && Date.now() - st.t0 < 1500,
  onFinish(state, ui) {
    ui.stageEl.textContent = T('校验完成');
    const sm = state.audit_summary;
    if (!sm) {
      ui.showResult(T('校验结果'), `<div class="ar-note">${esc(T('校验完成'))}</div>`);
      ui.unlock();
      return;
    }
    ui.showResult(T('校验结果'), `<div class="ar-grid">
      <div class="ar-item"><span>${T('ROM 完整')}</span><b>${fmtNum(sm.available)}</b><small>/ ${fmtNum(sm.machines)} ${T('台')}</small></div>
      <div class="ar-item"><span>${T('ROM 完整')}</span><b>${fmtNum(sm.roms_good)}</b><small>/ ${fmtNum(sm.roms_total)}</small></div>
      <div class="ar-item"><span>${T('缺 ROM')}</span><b>${fmtNum(sm.missing)}</b><small>${T('台')}</small></div>
      <div class="ar-item"><span>${T('坏 ROM')}</span><b>${fmtNum(sm.bad)}</b><small>${T('台')}</small></div>
      <div class="ar-item"><span>${T('CHD 完整')}</span><b>${fmtNum(sm.chds_good)}</b><small>/ ${fmtNum(sm.chds_total)}</small></div>
    </div>`);
    ui.unlock();
  },
});

onState((st, prog) => {
  auditModal.update(st, prog);
  // ROM 校验结束：弹窗没开时用 toast 提示结果（计数刷新由 app.js 的 pollState 负责）
  if (st.audit_at && auditUi.auditAt !== undefined && st.audit_at !== auditUi.auditAt) {
    const sm = st.audit_summary;
    if (sm && !auditModal.state.open) {
      toast(T('ROM 校验完成'), `${T('ROM 完整')} ${fmtNum(sm.available)} ${T('台 /')} ${fmtNum(sm.machines)} ${T('台 · ROM 完整')} ${fmtNum(sm.roms_good)}/${fmtNum(sm.roms_total)} ${T('· 缺 ROM')} ${fmtNum(sm.missing)} ${T('台 · 坏 ROM')} ${fmtNum(sm.bad)} ${T('台')}`, 'ok');
    }
  }
  if (st.audit_at) auditUi.auditAt = st.audit_at;
});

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
  auditModal.open();
  try { await apiPost('/api/audit'); pollState(); } catch (e) {
    auditModal.fail(e.message);
    toast(T('校验失败'), e.message, 'err');
  }
  setTimeout(() => b.classList.remove('spin'), 4000);
});

/* ---------------- custom window chrome (frameless WebView2 window) ---------------- */
export function initWindowChrome() {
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
  // the Rust shell calls window.__winMax(bool) when the native window changes state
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

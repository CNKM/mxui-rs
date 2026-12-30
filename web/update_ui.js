/* ============================================================
   update_ui.js - self-update UI: startup check, update modal, 关于 badge
   (talks to /api/update*; kept out of app.js so the update flow stays self-contained)
   ============================================================ */
import { esc, api, apiPost, sleep } from './util.js';
import { T } from './i18n.js';
import { S } from './state.js';
import { toast, openModal, closeModal } from './ui.js';

let updTimer = null;
let aboutWatchTimer = null;

export async function checkUpdateUi() {
  let u = null;
  for (let i = 0; i < 12; i++) {
    try { u = await api('/api/update'); } catch (e) { return; }
    if (u && (u.status === 'checking' || u.status === 'idle')) { await sleep(1000); continue; }
    break;
  }
  if (!u) return;
  S.update = u;
  if (!u.available) return;
  // let the first-run overlay finish before covering the screen
  for (let i = 0; i < 240; i++) {
    const bm = document.querySelector('#boot-modal');
    if (!bm || bm.classList.contains('gone')) break;
    await sleep(500);
  }
  showUpdateModal(u);
}

function updPct(u) {
  if (!u || !u.asset_size) return 0;
  return Math.min(99, Math.round((u.downloaded / u.asset_size) * 100));
}

// badge right after the version number in 设置 → 关于
export function syncAboutBadge() {
  const btn = document.querySelector('#about-upd');
  if (!btn) return;
  const u = S.update;
  if (!u) { btn.textContent = T('检测中…'); btn.className = 'upd-badge'; btn.disabled = true; return; }
  const st = u.status;
  btn.title = st === 'error' ? (T('检测失败：') + (u.error || T('未知错误')) + T('（点击重试）')) : T('检查更新 / 立即更新');
  if (st === 'downloading') {
    btn.textContent = `${T('更新中')} ${updPct(u)}%`; btn.className = 'upd-badge busy'; btn.disabled = true;
  } else if (st === 'ready') {
    btn.textContent = T('正在重启…'); btn.className = 'upd-badge busy'; btn.disabled = true;
  } else if (u.available) {
    btn.textContent = `${T('有新版 v')}${u.latest} ${T('· 点击更新')}`; btn.className = 'upd-badge new'; btn.disabled = false;
  } else if (st === 'checking' || st === 'idle') {
    btn.textContent = T('检测中…'); btn.className = 'upd-badge'; btn.disabled = true;
  } else if (st === 'error') {
    btn.textContent = T('检测失败 · 重试'); btn.className = 'upd-badge err'; btn.disabled = false;
  } else {
    btn.textContent = T('最新版本'); btn.className = 'upd-badge ok'; btn.disabled = false;
  }
}

function showUpdateModal(u, autostart = false) {
  if (document.querySelector('.modal.upd-modal')) return;
  const notes = (u.notes || '').trim();
  const short = notes.length > 2600 ? notes.slice(0, 2600) + '\n…' : notes;
  const html = `
    <div class="modal-head"><h3>${T('发现新版本')} <span class="mono upd-ver">v${esc(u.latest || '')}</span></h3><button class="icon-btn sm" data-modal-close>×</button></div>
    <div class="modal-body upd-body">
      <div class="upd-meta">${T('当前 v')}${esc(u.current || '')} ${T('→ 最新 v')}${esc(u.latest || '')}${u.published_at ? ` · ${esc(String(u.published_at).slice(0, 10))}` : ''}</div>
      ${short ? `<div class="upd-notes">${esc(short)}</div>` : `<div class="upd-notes">${T('修复问题并改进体验。')}</div>`}
      <div class="upd-progress hidden" id="upd-progress"><div class="upd-bar"><i id="upd-fill"></i></div><span id="upd-pct">${T('正在下载…')}</span></div>
    </div>
    <div class="modal-foot">
      ${u.url ? `<button class="btn ghost" id="upd-page">${T('打开发布页')}</button>` : ''}
      <button class="btn ghost" id="upd-later">${T('稍后')}</button>
      ${u.asset_url ? `<button class="btn primary" id="upd-go">${T('立即更新')}</button>` : ''}
    </div>`;
  const back = openModal(html, { cls: 'upd-modal', onClose: () => { if (updTimer) { clearInterval(updTimer); updTimer = null; } } });
  const q = (s) => back.querySelector(s);
  const page = q('#upd-page');
  if (page) page.addEventListener('click', () => { api('/api/open-url?u=' + encodeURIComponent(u.url || '')).catch(() => {}); });
  q('#upd-later').addEventListener('click', () => closeModal());
  const go = q('#upd-go');
  if (go) go.addEventListener('click', () => beginUpdate(back));
  if (autostart && go) beginUpdate(back);
}

// download (multi-threaded) + swap + restart, with live progress in the modal and the 关于 badge
async function beginUpdate(back) {
  const q = (s) => back.querySelector(s);
  const go = q('#upd-go');
  if (go) { go.disabled = true; go.textContent = T('正在下载…'); }
  try { await apiPost('/api/update/apply'); }
  catch (e) { toast(T('更新失败'), e.message, 'err'); if (go) { go.disabled = false; go.textContent = T('立即更新'); } return; }
  const prog = q('#upd-progress'), fill = q('#upd-fill'), pct = q('#upd-pct');
  if (prog) prog.classList.remove('hidden');
  const mb = (n) => (n / 1048576).toFixed(1) + ' MB';
  if (updTimer) clearInterval(updTimer);
  updTimer = setInterval(async () => {
    let s;
    try { s = await api('/api/update'); } catch (e) { return; }
    S.update = s;
    syncAboutBadge();
    if (s.status === 'downloading') {
      const p = updPct(s);
      if (fill) fill.style.width = p + '%';
      if (pct) pct.textContent = s.asset_size > 0 ? `${T('正在下载新版本…')} ${p}% (${mb(s.downloaded)} / ${mb(s.asset_size)})` : `${T('正在下载新版本…')} ${mb(s.downloaded)}`;
    } else if (s.status === 'ready') {
      if (fill) fill.style.width = '100%';
      if (pct) pct.textContent = T('下载完成，正在重启程序…');
      if (go) go.textContent = T('正在重启…');
      clearInterval(updTimer); updTimer = null;
    } else if (s.status === 'error') {
      if (pct) pct.textContent = T('更新失败：') + (s.error || T('未知错误'));
      if (go) { go.disabled = false; go.textContent = T('重试'); }
      clearInterval(updTimer); updTimer = null;
    }
  }, 300);
}

// click on the 关于 badge: update right away when a newer release is known, else re-check
export async function aboutUpdateClick() {
  const btn = document.querySelector('#about-upd');
  const u = S.update || {};
  if (u.available) { showUpdateModal(u, true); return; }
  if (u.status === 'downloading' || u.status === 'ready' || u.status === 'checking') return;
  if (btn) { btn.disabled = true; btn.textContent = T('检测中…'); }
  try { S.update = await apiPost('/api/update/check'); } catch (e) { toast(T('检查更新失败'), e.message, 'err'); }
  syncAboutBadge();
  if (S.update && S.update.available) showUpdateModal(S.update, true);
}

// /api/update is only polled while 设置 → 关于 is open (it used to be fetched on every state tick)
export function watchAboutBadge() {
  if (aboutWatchTimer) { clearTimeout(aboutWatchTimer); aboutWatchTimer = null; }
  const tick = async () => {
    aboutWatchTimer = null;
    if (!document.querySelector('#about-upd')) return;
    if (!updTimer) { // while a download is running beginUpdate() polls at 300 ms and syncs the badge itself
      try { S.update = await api('/api/update'); } catch (e) { /* keep the last known state */ }
      syncAboutBadge();
    }
    if (!document.querySelector('#about-upd')) return;
    aboutWatchTimer = setTimeout(tick, 900);
  };
  tick();
}

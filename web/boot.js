/* ============================================================
   boot.js - startup waiting overlay + first-run MAME folder prompt
   (kept apart from app.js so the onboarding flow can evolve on its own)
   ============================================================ */
import { fmtNum, apiPost, getSettings } from './util.js';
import { T } from './i18n.js';
import { toast } from './ui.js';
import { pollState, STAGE_LABEL } from './app.js';
import { onState } from './hooks.js';
import { openDirPicker } from './ini_tab.js';
import { openSettings } from './settings.js';

let bootEl = null, bootDone = false;
export function bootModal() {
  if (bootEl) return bootEl;
  bootEl = document.createElement('div');
  bootEl.id = 'boot-modal';
  bootEl.innerHTML = `<div class="boot-card">
    <div class="boot-head"><div class="boot-orb">M</div><div><div class="boot-title" id="boot-title">${T('正在准备游戏库')}</div><div class="boot-sub" id="boot-sub">${T('正在连接后端…')}</div></div></div>
    <div class="boot-stage"><span id="boot-stage">${T('初始化')}</span><span class="bs-pct" id="boot-pct"></span></div>
    <div class="boot-bar" id="boot-bar"><i id="boot-fill"></i></div>
    <p class="boot-note" id="boot-note">${T('首次启动会读取 MAME 机台列表并扫描 ROM（校验 CRC），每一步都有进度，完成后会自动进入主界面。')}</p>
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
let bootPickErr = '';
function bootPickMameDir() {
  const tmp = document.createElement('input');
  tmp.type = 'text'; tmp.style.display = 'none'; document.body.appendChild(tmp);
  tmp.addEventListener('input', async () => {
    const dir = tmp.value.trim();
    tmp.remove();
    if (!dir) return;
    try {
      const cfg = await getSettings();
      cfg.mame_dir = dir;
      const r = await apiPost('/api/settings', cfg);
      if (r.ok) { bootPickErr = ''; toast(T('MAME 目录已设置'), dir, 'ok'); bootDone = false; pollState(); }
    } catch (e) {
      // the backend refuses folders without mame.exe: keep the prompt open and show why
      bootPickErr = e.message;
      toast(T('目录无效'), e.message, 'err');
      pollState();
    }
  });
  openDirPicker(tmp);
}
function bindBootActions(actions) {
  const pick = actions.querySelector('#boot-pick');
  if (pick) pick.addEventListener('click', bootPickMameDir);
  const retry = actions.querySelector('#boot-retry');
  if (retry) retry.addEventListener('click', async () => {
    retry.disabled = true;
    try { await apiPost('/api/retry'); bootPickErr = ''; bootDone = false; pollState(); }
    catch (e) { toast(T('重试失败'), e.message, 'err'); retry.disabled = false; }
  });
  const os = actions.querySelector('#boot-open-settings');
  if (os) os.addEventListener('click', () => { hideBootModal(); openSettings('paths'); });
  const dismiss = actions.querySelector('#boot-dismiss');
  if (dismiss) dismiss.addEventListener('click', hideBootModal);
}
function updateBootModal(st, prog) {
  if (bootDone) return;
  const el = bootModal();
  const busy = !!st.busy;
  const noMame = !st.mame_exe_exists;
  const err = prog && prog.stage === 'error' ? (prog.msg || T('未知错误')) : '';
  const active = prog && prog.stage && prog.stage !== 'idle' && prog.stage !== 'error' && prog.stage !== 'audit-error';
  const q = (s) => el.querySelector(s);
  if (!busy && !noMame && !err && st.machine_count > 0) { hideBootModal(); return; }
  const actions = q('#boot-actions'), bar = q('#boot-bar'), fill = q('#boot-fill');
  actions.innerHTML = '';
  if (!busy && noMame) {
    // first run / wrong folder: always the friendly picker prompt, never a generic "失败" screen
    const cur = st.config && st.config.mame_dir;
    q('#boot-title').textContent = T('首次使用：请选择 MAME 目录');
    q('#boot-sub').textContent = cur ? `${T('当前目录里没有找到 mame.exe：')}${cur}` : T('还没有配置 MAME');
    q('#boot-stage').textContent = T('等待配置');
    q('#boot-pct').textContent = '';
    bar.classList.remove('indet'); fill.style.width = '0%';
    q('#boot-note').textContent = bootPickErr ? `${T('设置失败：')}${bootPickErr}` : T('点「选择 MAME 目录…」指定包含 mame.exe / mame.ini / roms 的文件夹（目录选择器里带 MAME 标记的就是）；选错会直接提示。也可以点「打开设置」到「设置 → 路径」里修改。');
    actions.innerHTML = `<button class="btn primary" id="boot-pick">${T('选择 MAME 目录…')}</button><button class="btn ghost" id="boot-open-settings">${T('打开设置')}</button>`;
    bindBootActions(actions);
    return;
  }
  if (!busy && err) {
    // background build failed: show the real reason instead of waiting forever
    q('#boot-title').textContent = T('初始化失败');
    q('#boot-sub').textContent = T('后台任务出错，已停止');
    q('#boot-stage').textContent = T('失败');
    q('#boot-pct').textContent = '';
    bar.classList.remove('indet'); fill.style.width = '0%';
    q('#boot-note').textContent = err;
    actions.innerHTML = `<button class="btn primary" id="boot-retry">${T('重试')}</button>` +
      (st.machine_count > 0 ? `<button class="btn ghost" id="boot-dismiss">${T('关闭')}</button>` : '') +
      `<button class="btn ghost" id="boot-open-settings">${T('打开设置')}</button>`;
    bindBootActions(actions);
    return;
  }
  q('#boot-title').textContent = T('正在准备游戏库');
  q('#boot-sub').textContent = (st.build ? 'MAME ' + st.build.split(' ')[0] : 'MAME —') + (st.machine_count ? ` ${T('· 已载入')} ${fmtNum(st.machine_count)} ${T('台')}` : '');
  if (active) {
    q('#boot-stage').textContent = STAGE_LABEL[prog.stage] || prog.stage;
    if (prog.total > 0) {
      const pct = Math.min(100, Math.round((prog.cur / prog.total) * 100));
      bar.classList.remove('indet');
      fill.style.width = pct + '%';
      q('#boot-pct').textContent = `${fmtNum(prog.cur)} / ${fmtNum(prog.total)} · ${pct}%`;
    } else {
      bar.classList.add('indet');
      q('#boot-pct').textContent = prog.cur > 0 ? `${fmtNum(prog.cur)} ${T('台')}` : '';
    }
  } else {
    q('#boot-stage').textContent = busy ? T('后台处理中…') : T('载入中…');
    bar.classList.add('indet');
    q('#boot-pct').textContent = '';
  }
  q('#boot-note').textContent = T('首次启动会读取 MAME 机台列表并扫描 ROM（校验 CRC），视机台与 ROM 数量可能需要几十秒到几分钟；每一步都有进度，完成后会自动进入主界面。');
}

onState((st, prog) => updateBootModal(st, prog));

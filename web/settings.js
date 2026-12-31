/* settings modal, game names list import dialog */
import { $, esc, fmtNum, api, apiPost, copyText } from './util.js';
import { T, LANG_CODE } from './i18n.js';
import { S, UI, ICON_MIN, ICON_MAX, ICON_DEFAULT } from './state.js';
import { toast, openModal, closeModal, applyTheme } from './ui.js';
import { closeCSelect, enhanceControls } from './ui_kit.js';
import { pollState, applyConfigToUi, loadFolders, clampIconSize, STAGE_LABEL } from './app.js';
import { onState } from './hooks.js';
import { renderIniTab, clearIniDraft, cancelIniTab, openDirPicker, openFilePicker } from './ini_tab.js';
import { syncAboutBadge, aboutUpdateClick, watchAboutBadge } from './update_ui.js';
import { reloadList } from './list.js';
import { createProgressModal } from './progress.js';

/* ---------------- settings ---------------- */
$('#btn-settings').addEventListener('click', () => openSettings());
function pathStatusText() {
  const i = S.info || {};
  if (!i.mame_exe_exists) return `${T('未找到 mame.exe：')}${i.mame_exe || ''}`;
  return `MAME ${i.build || '?'} · ${fmtNum(i.machine_count)} ${T('台 · 校验')} ${i.audit_at ? new Date(i.audit_at * 1000).toLocaleString() : T('未校验')}${i.audit_summary ? T(' · ROM 完整 ') + fmtNum(i.audit_summary.available) + T(' 台') : ''}`;
}
function fmtSize(n) {
  n = Number(n) || 0;
  return n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1024 / 1024).toFixed(2)} MB`;
}

export async function openSettings(tab = 'general') {
  const cfg = S.cfg || {};
  const html = `
  <div class="modal-head"><h3>${T('设置')}</h3><button class="icon-btn sm" data-modal-close>×</button></div>
  <div class="modal-tabs">
    <button class="modal-tab" data-st="general">${T('常规')}</button>
    <button class="modal-tab" data-st="paths">${T('路径')}</button>
    <button class="modal-tab" data-st="ini">${T('MAME 选项')}</button>
    <button class="modal-tab" data-st="appearance">${T('外观')}</button>
    <button class="modal-tab" data-st="database">${T('数据库')}</button>
    <button class="modal-tab" data-st="log">${T('日志')}</button>
    <button class="modal-tab" data-st="about">${T('关于')}</button>
  </div>
  <div class="modal-body" id="set-body"></div>
  <div class="modal-foot"><button class="btn ghost" data-modal-close>${T('关闭')}</button><button class="btn primary" id="set-save">${T('保存设置')}</button></div>`;
  const m = openModal(html, { cls: 'set-modal', onClose: () => { if (S.cfg) applyTheme(S.cfg.theme || 'aurora'); clearIniDraft(); cancelIniTab(); } });
  let curTab = tab;
  let iniSave = null;
  const body = m.querySelector('#set-body');
  // edits live in a draft so switching tabs never drops unsaved changes
  const draft = JSON.parse(JSON.stringify(cfg));
  draft.view = S.view || draft.view || 'list'; // the live view wins over the polled snapshot
  draft.icon_size = UI.iconSize;
  const harvest = () => {
    const g = (id) => body.querySelector(id);
    if (g('#st-view')) draft.view = g('#st-view').value;
    if (g('#st-lang')) draft.lang = g('#st-lang').value;
    if (g('#st-hide')) draft.hide_console = g('#st-hide').checked;
    if (g('#st-audit')) draft.auto_audit = g('#st-audit').checked;
    if (g('#st-extra')) draft.extra_args = g('#st-extra').value;
    if (g('#st-nameslist')) draft.names_list = g('#st-nameslist').value.trim();
    if (g('#st-theme')) draft.theme = g('#st-theme').value;
    if (g('#st-iconsize')) draft.icon_size = clampIconSize(g('#st-iconsize').value);
    if (g('#st-mamedir')) draft.mame_dir = g('#st-mamedir').value.trim();
    if (g('#st-mameexe')) draft.mame_exe = g('#st-mameexe').value.trim() || 'mame.exe';
  };
  const renderTab = async () => {
    cancelIniTab(); // an in-flight ini fetch must not paint into a tab that is no longer active
    iniSave = null;
    m.querySelectorAll('.modal-tab').forEach((b) => b.classList.toggle('active', b.dataset.st === curTab));
    // the save button always reads 保存设置 (no per-tab renaming: it confused people)
    m.querySelector('#set-save').style.display = (curTab === 'about' || curTab === 'log' || curTab === 'database') ? 'none' : '';
    if (curTab === 'general') {
      body.innerHTML = `
      <div class="form-row"><div class="fl">${T('语言')}<small>${T('界面语言，保存后立即生效')}</small></div><select id="st-lang"><option value="zh">中文</option><option value="en">English</option></select></div>
      <div class="form-row"><div class="fl">${T('游戏名称列表')}<small>${T('游戏名称列表文件（如 mame_cn.lst）')}</small></div><div class="ctl-path"><input id="st-nameslist" type="text" value="${esc(draft.names_list || '')}" placeholder="${T('默认（不启用）')}"><button type="button" class="path-browse" id="st-nameslist-browse">${T('浏览')}</button><button type="button" class="path-browse" id="st-nameslist-clear">${T('清除')}</button></div></div>
      <div class="form-row"><div class="fl">${T('视图')}<small>${T('列表显示 / 封面网格，与顶栏切换同步')}</small></div><select id="st-view"><option value="list">${T('列表')}</option><option value="grid">${T('封面网格')}</option></select></div>
      <div class="form-row"><div class="fl">${T('隐藏 MAME 控制台窗口')}</div><label class="switch"><input type="checkbox" id="st-hide"><i></i></label></div>
      <div class="form-row"><div class="fl">${T('启动后自动校验 ROM')}<small>${T('扫描 rompath 下 zip 并校验 CRC')}</small></div><label class="switch"><input type="checkbox" id="st-audit"><i></i></label></div>
      <div class="form-row"><div class="fl">${T('MAME 附加参数')}<small>${T('每次启动都会附加，如 -skip_gameinfo -nothrottle')}</small></div><input id="st-extra" type="text" value="${esc(draft.extra_args || '')}"></div>`;
      body.querySelector('#st-view').value = draft.view || 'list';
      body.querySelector('#st-lang').value = draft.lang === 'en' ? 'en' : 'zh';
      body.querySelector('#st-hide').checked = draft.hide_console !== false;
      body.querySelector('#st-audit').checked = draft.auto_audit !== false;
      body.querySelector('#st-nameslist-browse').addEventListener('click', () => openFilePicker(body.querySelector('#st-nameslist')));
      body.querySelector('#st-nameslist-clear').addEventListener('click', () => {
        const i = body.querySelector('#st-nameslist');
        i.value = '';
        i.dispatchEvent(new Event('input', { bubbles: true }));
      });
    } else if (curTab === 'paths') {
      body.innerHTML = `
      <div class="form-row"><div class="fl">${T('MAME 目录')}<small>${T('包含 mame.exe / mame.ini / roms / dats 的目录')}</small></div><div class="ctl-path"><svg class="path-ico" viewBox="0 0 16 16"><path d="M1.8 4.2c0-.6.5-1.1 1.1-1.1h3l1.4 1.5h5.8c.6 0 1.1.5 1.1 1.1v6.1c0 .6-.5 1.1-1.1 1.1H2.9c-.6 0-1.1-.5-1.1-1.1z"/></svg><input id="st-mamedir" type="text" value="${esc(draft.mame_dir || '')}"><button type="button" class="path-browse" id="st-mamedir-browse" title="${T('浏览文件夹…')}">${T('浏览')}</button></div></div>
      <div class="form-row"><div class="fl">${T('MAME 可执行文件')}<small>${T('相对 MAME 目录或绝对路径')}</small></div><input id="st-mameexe" type="text" value="${esc(draft.mame_exe || 'mame.exe')}"></div>
      <div class="form-row"><div class="fl">${T('本机状态')}</div><div class="path-status${S.info && !S.info.mame_exe_exists ? ' bad' : ''}">${esc(pathStatusText())}</div></div>
      <div class="muted path-note" style="margin-top:8px">
        <div>${T('数据文件：SQLite 位于')} <span class="mono">${esc(S.info ? S.info.config_dir : '')}</span></div>
        <div>${T('修改 MAME 目录后保存会重建机台索引并重新校验 ROM。')}</div>
      </div>`;
      body.querySelector('#st-mamedir-browse').addEventListener('click', () => openDirPicker(body.querySelector('#st-mamedir')));
    } else if (curTab === 'appearance') {
      body.innerHTML = `
      <div class="form-row"><div class="fl">${T('主题')}</div><select id="st-theme"><option value="aurora">${T('极光 Aurora（默认）')}</option><option value="ember">${T('熔岩 Ember')}</option><option value="matrix">${T('矩阵 Matrix')}</option></select></div>
      <div class="form-row"><div class="fl">${T('列表图标大小')}<small>${ICON_MIN}–${ICON_MAX} ${T('px，列表行高随图标变化')}</small></div><input id="st-iconsize" type="number" min="${ICON_MIN}" max="${ICON_MAX}" step="1" value="${draft.icon_size || ICON_DEFAULT}"></div>
      <div class="muted" style="margin-top:8px">${T('主题会立即应用到界面。')}</div>`;
      body.querySelector('#st-theme').value = draft.theme || 'aurora';
      body.querySelector('#st-theme').addEventListener('change', (e) => applyTheme(e.target.value));
    } else if (curTab === 'ini') {
      closeCSelect();
      iniSave = await renderIniTab(body);
    } else if (curTab === 'database') {
      closeCSelect();
      body.innerHTML = `
      <div class="log-head">
        <div class="log-meta"><span>${T('数据库文件')}</span><b class="mono log-name" id="db-path" role="button" tabindex="0"></b></div>
        <div class="log-actions"><span class="log-size" id="db-size">${T('读取中…')}</span><button type="button" class="btn ghost sm" id="db-refresh">${T('刷新')}</button></div>
      </div>
      <div class="db-stats" id="db-stats"></div>
      <div class="db-ops">
        <div class="db-op">
          <div class="db-op-text"><b>${T('整理数据库')}</b><small>${T('合并 WAL 后执行 VACUUM 重建数据库并更新查询统计（ANALYZE）。VACUUM 只回收已删除数据留下的空闲页，没有空闲页时文件大小不会变小，但会整理碎片、刷新统计。机台很多时约需几秒。')}</small></div>
          <button type="button" class="btn ghost sm" id="db-optimize">${T('整理数据库')}</button>
        </div>
        <div class="db-op">
          <div class="db-op-text"><b>${T('检查数据库')}</b><small>${T('执行 PRAGMA integrity_check，检查数据库页面与索引是否完整（只读，不改动数据）。')}</small></div>
          <button type="button" class="btn ghost sm" id="db-integrity">${T('检查数据库')}</button>
        </div>
      </div>
      <div class="muted db-note" id="db-note"></div>`;
      const pathEl = body.querySelector('#db-path');
      const sizeEl = body.querySelector('#db-size');
      const statsEl = body.querySelector('#db-stats');
      const noteEl = body.querySelector('#db-note');
      const optBtn = body.querySelector('#db-optimize');
      const integBtn = body.querySelector('#db-integrity');
      const copyDbPath = async () => {
        const full = pathEl.dataset.copy || '';
        if (!full) return;
        if (await copyText(full)) toast(T('已复制路径'), full, 'ok');
        else toast(T('复制失败'), '', 'err');
      };
      pathEl.addEventListener('click', copyDbPath);
      pathEl.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); copyDbPath(); } });
      let optArmed = false, optTimer = null;
      const disarmOpt = () => { optArmed = false; clearTimeout(optTimer); optBtn.textContent = T('整理数据库'); optBtn.classList.remove('armed'); };
      const setBusy = (busy) => {
        optBtn.disabled = busy;
        integBtn.disabled = busy;
        const tip = busy ? T('正在建库或校验 ROM，请稍后再试') : '';
        optBtn.title = tip;
        integBtn.title = tip;
      };
      const loadDb = async () => {
        try {
          const d = await api('/api/db');
          const full = d.path || '';
          pathEl.textContent = full.split(/[\\/]/).filter(Boolean).pop() || 'mxui.db';
          pathEl.title = full;
          pathEl.dataset.copy = full;
          const total = (Number(d.size) || 0) + (Number(d.wal_size) || 0);
          sizeEl.textContent = T('数据库大小：') + fmtSize(total);
          sizeEl.title = fmtSize(d.size) + (d.wal_size ? ' + WAL ' + fmtSize(d.wal_size) : '');
          const tiles = [
            [T('机台总数'), fmtNum(d.machines)],
            [T('已校验机台'), fmtNum(d.audited)],
            [T('收藏'), fmtNum(d.favorites)],
            [T('好玩度记录'), fmtNum(d.ratings)],
            [T('游玩次数'), fmtNum(d.plays_total)],
            [T('DAT 资料条目'), fmtNum(d.dats)],
          ];
          statsEl.innerHTML = tiles.map(([k, v]) => `<div class="db-stat"><span>${esc(k)}</span><b>${esc(v)}</b></div>`).join('');
          const busy = !!d.busy || !!d.auditing;
          setBusy(busy);
          if (busy) disarmOpt();
          noteEl.textContent = T('空闲页：{n}，可回收约 {size}', { n: fmtNum(Number(d.free_pages) || 0), size: fmtSize(Number(d.reclaimable) || 0) });
        } catch (e) {
          statsEl.innerHTML = '';
          sizeEl.textContent = '';
          noteEl.textContent = '';
          toast(T('读取失败：'), (e && e.message) || '', 'err');
        }
      };
      optBtn.addEventListener('click', async () => {
        if (optBtn.disabled) return;
        if (!optArmed) {
          optArmed = true;
          optBtn.textContent = T('再点一次确认整理');
          optBtn.classList.add('armed');
          optTimer = setTimeout(disarmOpt, 3000);
          return;
        }
        disarmOpt();
        optBtn.disabled = true;
        integBtn.disabled = true;
        optBtn.textContent = T('整理中…');
        try {
          const r = await apiPost('/api/db/optimize', {});
          const freed = Number(r.freed) || 0;
          toast(T('数据库已整理'), freed ? T('已回收 {n}，索引统计已更新', { n: fmtSize(freed) }) : T('没有可回收的空闲空间，已更新索引统计'), 'ok');
          await loadDb();
        } catch (e) {
          toast(T('整理失败'), (e && e.message) || '', 'err');
          await loadDb();
        } finally {
          disarmOpt(); // restore the label (整理数据库) now that the run is over
        }
      });
      integBtn.addEventListener('click', async () => {
        if (integBtn.disabled) return;
        integBtn.disabled = true;
        optBtn.disabled = true;
        integBtn.textContent = T('检查中…');
        try {
          const r = await apiPost('/api/db/integrity', {});
          const secs = ((Number(r.elapsed_ms) || 0) / 1000).toFixed(1);
          if (r.healthy) toast(T('数据库完整'), T('未发现错误（用时 {n} 秒）', { n: secs }), 'ok');
          else toast(T('数据库存在问题'), (r.messages || []).slice(0, 3).join('; '), 'err');
        } catch (e) {
          toast(T('检查失败'), (e && e.message) || '', 'err');
        } finally {
          integBtn.textContent = T('检查数据库');
          integBtn.disabled = false;
          optBtn.disabled = false;
        }
      });
      body.querySelector('#db-refresh').addEventListener('click', loadDb);
      await loadDb();
    } else if (curTab === 'log') {
      closeCSelect();
      body.innerHTML = `
      <div class="log-head">
        <div class="log-meta"><span>${T('日志文件')}</span><b class="mono log-name" id="log-path" role="button" tabindex="0"></b></div>
        <div class="log-actions"><span class="log-size" id="log-size">${T('读取中…')}</span><button type="button" class="btn ghost sm" id="log-refresh">${T('刷新')}</button><button type="button" class="btn danger sm" id="log-clear">${T('清理日志')}</button></div>
      </div>
      <pre class="log-view" id="log-view">${T('读取中…')}</pre>
      <div class="muted log-note" id="log-note"></div>`;
      const view = body.querySelector('#log-view');
      const sizeEl = body.querySelector('#log-size');
      const noteEl = body.querySelector('#log-note');
      const pathEl = body.querySelector('#log-path');
      const copyLogPath = async () => {
        const full = pathEl.dataset.copy || '';
        if (!full) return;
        if (await copyText(full)) toast(T('已复制路径'), full, 'ok');
        else toast(T('复制失败'), '', 'err');
      };
      pathEl.addEventListener('click', copyLogPath);
      pathEl.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); copyLogPath(); }
      });
      const loadLog = async () => {
        view.textContent = T('读取中…');
        try {
          const r = await api('/api/log');
          const full = r.path || '';
          pathEl.textContent = full.split(/[\\/]/).filter(Boolean).pop() || 'mxui.log';
          pathEl.title = full;
          pathEl.dataset.copy = full;
          sizeEl.textContent = T('日志大小：') + fmtSize(Number(r.size) || 0);
          view.textContent = r.content || T('（日志为空）');
          noteEl.textContent = r.truncated ? T('日志较大，仅显示最后 {n} 的内容', { n: fmtSize(Number(r.limit) || 0) }) : '';
          view.scrollTop = view.scrollHeight;
        } catch (e) {
          view.textContent = T('读取失败：') + ((e && e.message) || e);
          sizeEl.textContent = '';
          noteEl.textContent = '';
        }
      };
      const clearBtn = body.querySelector('#log-clear');
      let armed = false, armTimer = null;
      const disarm = () => { armed = false; clearTimeout(armTimer); clearBtn.textContent = T('清理日志'); clearBtn.classList.remove('armed'); };
      clearBtn.addEventListener('click', async () => {
        if (!armed) {
          armed = true;
          clearBtn.textContent = T('再点一次确认清理');
          clearBtn.classList.add('armed');
          armTimer = setTimeout(disarm, 3000);
          return;
        }
        disarm();
        try {
          const r = await apiPost('/api/log/clear', {});
          toast(T('日志已清理'), r.freed ? T('已释放 {n}', { n: fmtSize(Number(r.freed) || 0) }) : '', 'ok');
          await loadLog();
        } catch (e) { toast(T('清理失败'), (e && e.message) || '', 'err'); }
      });
      body.querySelector('#log-refresh').addEventListener('click', loadLog);
      await loadLog();
    } else if (curTab === 'about') {
      closeCSelect();
      const ver = (S.info && S.info.version) || '';
      body.innerHTML = `
      <div class="about-card">
        <div class="about-brand">
          <span class="about-logo">M</span>
          <div><div class="about-name">MXUI·RS</div><div class="about-sub">${T('MAME 的 GUI 外壳 · Rust 后端 + WebView2 界面')}</div></div>
        </div>
        <div class="about-rows">
          <div class="about-row"><span>${T('版本')}</span><span class="about-ver"><b class="mono">v${esc(ver)}</b><button type="button" class="upd-badge" id="about-upd" title="${T('检查更新 / 立即更新')}">${T('检测中…')}</button></span></div>
          <div class="about-row"><span>${T('作者')}</span><b>PeerLessSoul</b></div>
          <div class="about-row"><span>${T('项目地址')}</span><a href="https://github.com/CNKM/mxui-rs">https://github.com/CNKM/mxui-rs</a></div>
        </div>
        <div class="about-tip">
        <p>${T('只是 MAME 的 GUI 外壳：')}</p>
        <p>${T('需要本机已有能正常运行的 MAME，不包含 MAME 与游戏 ROM。')}</p>
        <p>${T('请先把 MAME 本身跑顺，再接入本界面；游戏 ROM 请自行准备。')}</p>
      </div>
      </div>`;
      const ub = body.querySelector('#about-upd');
      if (ub) {
        ub.addEventListener('click', aboutUpdateClick);
        syncAboutBadge();
        watchAboutBadge();
      }
    }
    enhanceControls(body);
  };
  m.querySelectorAll('.modal-tab').forEach((b) => b.addEventListener('click', () => { harvest(); curTab = b.dataset.st; renderTab(); }));
  await renderTab();

  m.querySelector('#set-save').addEventListener('click', async () => {
    if (curTab === 'ini') {
      if (iniSave) await iniSave();
      return;
    }
    harvest();
    const next = draft;
    const namesChanged = (next.names_list || '') !== (cfg.names_list || '');
    try {
      const r = await apiPost('/api/settings', next);
      if (r.ok) {
        // a language change reloads the page so every label is rebuilt in the new language
        if ((next.lang === 'en' ? 'en' : 'zh') !== (LANG_CODE === 'en' ? 'en' : 'zh')) { location.reload(); return; }
        if (r.warning) toast(T('设置已保存'), r.warning, 'err');
        else toast(T('设置已保存'), '', 'ok');
        closeModal();
        await pollState();
        applyConfigToUi(); // view / icon size / rail state take effect at once
        applyTheme(next.theme || 'aurora');
        await loadFolders();
        reloadList();
        // 游戏名称列表变了：弹进度框等后台导入完成（避免用户以为没反应直接关程序）
        if (namesChanged) namesModal.open();
      }
    } catch (e) { toast(T('保存失败'), e.message, 'err'); }
  });
}

/* ---------------- 游戏名称列表导入弹窗 ---------------- */
const namesModal = createProgressModal({
  prefix: 'names',
  title: T('游戏名称列表'),
  busyText: T('正在导入游戏名称列表…'),
  busyCloseText: T('导入中…'),
  errorTitle: T('导入失败'),
  errorStages: ['error'],
  onStage(st, p, ui) {
    if (p.stage === 'names') {
      st.seen = true;
      ui.stageEl.textContent = T('正在导入游戏名称列表…');
      if (p.total > 0) {
        const pct = Math.min(100, Math.round((p.cur / p.total) * 100));
        ui.setBar(pct);
        ui.pctEl.textContent = pct + '%';
      } else { ui.setBar(null); ui.pctEl.textContent = ''; }
      return true;
    }
    if (p.stage && p.stage !== 'idle') {
      // 其它阶段（例如同时换了 MAME 目录触发重建）：照常显示阶段名，继续等 names 阶段
      ui.stageEl.textContent = STAGE_LABEL[p.stage] || p.stage;
      ui.setBar(null);
      ui.pctEl.textContent = '';
      return true;
    }
    return false;
  },
  // 还没看到 names 阶段：后台任务可能刚启动（busy）——等；空闲了才认为结束
  waitFor: (state, p, st) => !st.seen && state.busy,
  onFinish(state, ui) {
    ui.stageEl.textContent = T('导入完成');
    const file = (S.cfg && S.cfg.names_list) || '';
    const n = Number(state.names_count) || 0;
    const note = file
      ? T('已导入 {n} 条 · {file}', { n: fmtNum(n), file })
      : T('已恢复默认名称');
    ui.showResult(T('导入完成'), `<div class="ar-note">${esc(note)}</div>`);
    ui.unlock();
  },
});
onState((st, prog) => namesModal.update(st, prog));

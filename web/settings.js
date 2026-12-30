'use strict';
/* settings modal, theme, game names list import dialog */
/* ---------------- settings ---------------- */
$('#btn-settings').addEventListener('click', () => openSettings());
function pathStatusText() {
  const i = S.info || {};
  if (!i.mame_exe_exists) return `${T('未找到 mame.exe：')}${i.mame_exe || ''}`;
  return `MAME ${i.build || '?'} · ${fmtNum(i.machine_count)} ${T('台 · 校验')} ${i.audit_at ? new Date(i.audit_at * 1000).toLocaleString() : T('未校验')}${i.audit_summary ? T(' · 可运行 ') + fmtNum(i.audit_summary.available) + T(' 台') : ''}`;
}
async function openSettings(tab = 'general') {
  const cfg = S.cfg || {};
  const html = `
  <div class="modal-head"><h3>${T('设置')}</h3><button class="icon-btn sm" onclick="closeModal()">×</button></div>
  <div class="modal-tabs">
    <button class="modal-tab" data-st="general">${T('常规')}</button>
    <button class="modal-tab" data-st="paths">${T('路径')}</button>
    <button class="modal-tab" data-st="ini">${T('MAME 选项')}</button>
    <button class="modal-tab" data-st="appearance">${T('外观')}</button>
    <button class="modal-tab" data-st="about">${T('关于')}</button>
  </div>
  <div class="modal-body" id="set-body"></div>
  <div class="modal-foot"><button class="btn ghost" onclick="closeModal()">${T('关闭')}</button><button class="btn primary" id="set-save">${T('保存设置')}</button></div>`;
  const m = openModal(html, { wide: true, cls: 'set-modal', onClose: () => { if (S.cfg) applyTheme(S.cfg.theme || 'aurora'); clearIniDraft(); } });
  let curTab = tab;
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
    m.querySelectorAll('.modal-tab').forEach((b) => b.classList.toggle('active', b.dataset.st === curTab));
    // the save button always reads 保存设置 (no per-tab renaming: it confused people)
    m.querySelector('#set-save').style.display = curTab === 'about' ? 'none' : '';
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
      <div class="form-row"><div class="fl">${T('本机状态')}<small${S.info && !S.info.mame_exe_exists ? ' style="color:var(--bad)"' : ''}>${esc(pathStatusText())}</small></div><div></div></div>
      <div class="muted" style="margin-top:8px">${T('数据文件：SQLite 位于')} <span class="mono">${esc(S.info ? S.info.config_dir : '')}</span>${T('。修改 MAME 目录后保存会重建机台索引并重新校验 ROM。')}</div>`;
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
      await renderIniTab(body);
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
        <div class="about-tip">${T('只是 MAME 的 GUI 外壳：需要本机已有能正常运行的 MAME，不包含 MAME 与游戏 ROM。请先把 MAME 本身跑顺，再接入本界面；游戏 ROM 请自行准备。')}</div>
      </div>`;
      const ub = body.querySelector('#about-upd');
      if (ub) {
        ub.addEventListener('click', aboutUpdateClick);
        syncAboutBadge();
        api('/api/update').then((u) => { S.update = u; syncAboutBadge(); }).catch(() => {});
      }
    }
    enhanceControls(body);
  };
  m.querySelectorAll('.modal-tab').forEach((b) => b.addEventListener('click', () => { harvest(); curTab = b.dataset.st; renderTab(); }));
  await renderTab();

  m.querySelector('#set-save').addEventListener('click', async () => {
    if (curTab === 'ini') {
      if (body._iniSave) await body._iniSave();
      return;
    }
    harvest();
    const next = draft;
    const namesChanged = (next.names_list || '') !== (cfg.names_list || '');
    try {
      const r = await api('/api/settings', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(next) });
      if (r.ok) {
        // a language change reloads the page so every label is rebuilt in the new language
        if ((next.lang === 'en' ? 'en' : 'zh') !== (window.LANG_CODE === 'en' ? 'en' : 'zh')) { location.reload(); return; }
        toast(T('设置已保存'), '', 'ok');
        closeModal();
        await pollState();
        applyConfigToUi(); // view / icon size / rail state take effect at once
        applyTheme(next.theme || 'aurora');
        await loadFolders();
        reloadList();
        // 游戏名称列表变了：弹进度框等后台导入完成（避免用户以为没反应直接关程序）
        if (namesChanged) openNamesModal();
      }
    } catch (e) { toast(T('保存失败'), e.message, 'err'); }
  });
}

function applyTheme(theme) {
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
function hexA(hex, a) {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255},${(n >> 8) & 255},${n & 255},${a})`;
}

/* ---------------- 游戏名称列表导入弹窗 ---------------- */
function openNamesModal() {
  if ($('#modal-root').lastElementChild) closeModal(true);
  const html = `
    <div class="modal-head"><h3>${T('游戏名称列表')}</h3></div>
    <div class="modal-body">
      <div class="boot-stage"><span id="names-stage">${T('正在导入游戏名称列表…')}</span><span class="bs-pct" id="names-pct"></span></div>
      <div class="boot-bar indet" id="names-bar"><i id="names-fill"></i></div>
      <div class="audit-result hidden" id="names-result"></div>
    </div>
    <div class="modal-foot"><button class="btn primary" id="names-close" disabled>${T('导入中…')}</button></div>`;
  UI.namesUi.open = true; UI.namesUi.seen = false; UI.namesUi.done = false; UI.namesUi.t0 = Date.now();
  UI.modalLocked = true; // 导入完成前不允许关闭
  const m = openModal(html, { cls: 'audit-modal', onClose: () => { UI.namesUi.open = false; UI.modalLocked = false; } });
  m.querySelector('#names-close').addEventListener('click', () => closeModal());
}
function unlockNames() {
  UI.modalLocked = false;
  const btn = $('#names-close');
  if (btn) { btn.disabled = false; btn.textContent = T('关闭'); }
}
function updateNamesModal(st, prog) {
  if (!UI.namesUi.open) return;
  const stageEl = $('#names-stage');
  if (!stageEl) return;
  const bar = $('#names-bar'), fill = $('#names-fill'), pctEl = $('#names-pct'), res = $('#names-result');
  const p = prog || {};
  if (p.stage === 'error') {
    UI.namesUi.seen = true; UI.namesUi.done = true;
    bar.classList.remove('indet'); fill.style.width = '0%';
    stageEl.textContent = T('导入失败'); pctEl.textContent = '';
    res.innerHTML = `<div class="ar-title">${T('导入失败')}</div><div class="ar-note">${esc(p.msg || T('未知错误'))}</div>`;
    res.classList.remove('hidden');
    unlockNames();
    return;
  }
  if (p.stage === 'names') {
    UI.namesUi.seen = true;
    stageEl.textContent = T('正在导入游戏名称列表…');
    if (p.total > 0) {
      const pct = Math.min(100, Math.round((p.cur / p.total) * 100));
      bar.classList.remove('indet'); fill.style.width = pct + '%';
      pctEl.textContent = pct + '%';
    } else { bar.classList.add('indet'); pctEl.textContent = ''; }
    return;
  }
  if (p.stage && p.stage !== 'idle') {
    // 其它阶段（例如同时换了 MAME 目录触发重建）：照常显示阶段名，继续等 names 阶段
    stageEl.textContent = STAGE_LABEL[p.stage] || p.stage;
    bar.classList.add('indet'); pctEl.textContent = '';
    return;
  }
  // 还没看到 names 阶段：后台任务可能刚启动（busy）——等；空闲了才认为结束
  if (!UI.namesUi.seen && st.busy) return;
  if (UI.namesUi.done) return;
  UI.namesUi.done = true;
  bar.classList.remove('indet'); fill.style.width = '100%';
  stageEl.textContent = T('导入完成'); pctEl.textContent = '';
  const file = (S.cfg && S.cfg.names_list) || '';
  const n = Number(st.names_count) || 0;
  const note = file
    ? T('已导入 {n} 条 · {file}', { n: fmtNum(n), file })
    : T('已恢复默认名称');
  res.innerHTML = `<div class="ar-title">${T('导入完成')}</div><div class="ar-note">${esc(note)}</div>`;
  res.classList.remove('hidden');
  unlockNames();
}

'use strict';
/* detail panel, lightbox, launching games, IPS patches */
/* ---------------- selection / detail ---------------- */
async function selectMachine(name) {
  if (!name) return;
  S.selected = name;
  S.detail = null;
  S.infoTexts = null;
  S.artKinds = null;
  S.detailTab = 'art';
  const seq = ++UI.selectSeq;
  syncSelection();
  $('#detail-empty').classList.add('hidden');
  $('#detail-inner').classList.remove('hidden');
  $('#detail-inner').innerHTML = `<div style="padding:30px;display:flex;flex-direction:column;gap:12px"><div class="skeleton" style="height:150px"></div><div class="skeleton" style="height:24px;width:70%"></div><div class="skeleton" style="height:16px;width:45%"></div><div class="skeleton" style="height:90px"></div></div>`;
  try {
    const [d, info, art] = await Promise.all([
      api('/api/game/' + encodeURIComponent(name)),
      api('/api/game/' + encodeURIComponent(name) + '/info').catch(() => ({})),
      api('/api/game/' + encodeURIComponent(name) + '/art').catch(() => ({ kinds: [] })),
    ]);
    if (seq !== UI.selectSeq) return;
    S.detail = d;
    S.infoTexts = info || {};
    S.artKinds = art.kinds || [];
    renderDetail();
  } catch (e) {
    if (seq !== UI.selectSeq) return;
    $('#detail-inner').innerHTML = `<div style="padding:24px;color:var(--txt-2)">${T('加载失败：')}${esc(e.message)}</div>`;
  }
}

const DRIVER_NAMES = ['Good', 'Imperfect', 'Preliminary'];
const MTYPE_NAMES = [T('街机'), T('家用机'), T('系统'), T('设备')];

function statusChip(ds) {
  if (ds === 0) return '<span class="meta-chip ok">● Good</span>';
  if (ds === 1) return '<span class="meta-chip warn">● Imperfect</span>';
  return '<span class="meta-chip bad">● Preliminary</span>';
}

function renderDetail() {
  const d = S.detail;
  if (!d) return;
  const a = d.audit || {};
  const loc = d.localized || '';
  const title = loc || d.description || d.name;
  const sub = loc ? (d.description || '') : '';
  const fav = d.favorite ? 'on' : '';
  const romsOk = a.audited && a.roms_bad === 0 && (a.roms_good === a.roms_total);
  const romCls = !a.audited ? '' : (romsOk ? 'ok' : (a.roms_bad > 0 ? 'bad' : 'warn'));
  const disp = (d.displays && d.displays[0]) || null;

  let html = `
  <div class="d-hero">
    <img src="/api/art/title/${encodeURIComponent(d.name)}" onerror="this.onerror=null;this.src='/api/art/snap/${encodeURIComponent(d.name)}';this.onerror=function(){this.style.display='none'}">
    <div class="d-scrim"></div>
    <button class="d-fav ${fav}" id="d-fav" title="${T('收藏 / 取消收藏')}">★</button>
    <button class="d-close" id="d-close" title="${T('关闭')}">×</button>
  </div>
  <div class="d-head">
    <div class="d-title">${esc(title)}</div>
    ${sub ? `<div class="d-sub">${esc(sub)}</div>` : ''}
    <div class="d-meta">
      ${statusChip(d.drv_status)}
      <span class="meta-chip"><b>${esc(d.year || '----')}</b></span>
      <span class="meta-chip">${esc(d.manufacturer || T('未知厂商'))}</span>
      <span class="meta-chip accent">${MTYPE_NAMES[d.mtype] ?? '—'}</span>
      ${a.available ? `<span class="meta-chip ok">${T('✓ 可运行')}</span>` : `<span class="meta-chip bad">${T('✕ ROM 不完整')}</span>`}
      ${d.savestate >= 1 ? `<span class="meta-chip">${T('存档 ✓')}</span>` : ''}
    </div>
  </div>
  <div class="d-actions">
    <button class="btn primary" id="d-play"><svg viewBox="0 0 24 24"><path d="M8 5v14l11-7z"/></svg>${T('开始游戏')}</button>
    <button class="btn ghost icon-only" id="d-adv" title="${T('高级启动（存档/录像/参数）')}">⚙</button>
    <button class="btn ghost icon-only" id="d-ips" title="${T('IPS 补丁')}">✦</button>
    <div class="hero-rate d-rate" id="d-rate" title="${T('好玩度（-10 ~ 10，默认 0）：大拇指朝上 +1，朝下 -1；越高，随机精选越容易抽到它；越低越难抽到，可以为负数')}">
      <span class="rate-label">${T('好玩度')}</span>
      <button class="rate-btn down" id="d-rate-down" title="${T('不好玩（好玩度 -1，随机到的概率降低）')}"><svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor" aria-hidden="true"><path d="M15 3H6c-.83 0-1.54.5-1.84 1.22l-3.02 7.05c-.09.23-.14.47-.14.73v2c0 1.1.9 2 2 2h6.31l-.95 4.57-.03.32c0 .41.17.79.44 1.06L9.83 23l6.59-6.59c.36-.36.58-.86.58-1.41V5c0-1.1-.9-2-2-2zm4 0v12h4V3h-4z"/></svg></button>
      <b class="rate-score" id="d-rate-score">0</b>
      <button class="rate-btn up" id="d-rate-up" title="${T('好玩（好玩度 +1，随机到的概率提高）')}"><svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor" aria-hidden="true"><path d="M2 20h2c.55 0 1-.45 1-1v-9c0-.55-.45-1-1-1H2v11zm19.83-7.12c.11-.25.17-.52.17-.8V11c0-1.1-.9-2-2-2h-5.5l.92-4.65c.05-.22.02-.46-.08-.66-.23-.45-.52-.86-.88-1.22L14 2 7.59 8.41C7.21 8.79 7 9.3 7 9.83v7.84C7 18.95 8.05 20 9.34 20h8.11c.7 0 1.36-.37 1.72-.97l2.66-6.15z"/></svg></button>
    </div>
  </div>
  <div class="d-tabs">
    ${tabBtn('art', T('图集'))}${tabBtn('overview', T('概览'))}${tabBtn('info', T('资料'))}${tabBtn('roms', 'ROM')}${tabBtn('details', T('详情'))}
  </div>
  <div class="d-body" id="d-body"></div>`;

  $('#detail-inner').innerHTML = html;
  $('#d-close').addEventListener('click', () => { S.selected = null; $('#detail-empty').classList.remove('hidden'); $('#detail-inner').classList.add('hidden'); syncSelection(); });
  $('#d-fav').addEventListener('click', toggleFavorite);
  $('#d-play').addEventListener('click', () => runMachine(d.name));
  $('#d-adv').addEventListener('click', () => openRunAdvance(d.name));
  $('#d-ips').addEventListener('click', () => openIps(d.name));
  showDetailRating(d.score ?? 0);
  $('#d-rate-down').addEventListener('click', () => rateDetail(-1));
  $('#d-rate-up').addEventListener('click', () => rateDetail(1));
  $$('.d-tab', $('#detail-inner')).forEach((b) => b.addEventListener('click', () => { S.detailTab = b.dataset.tab; $$('.d-tab', $('#detail-inner')).forEach((x) => x.classList.toggle('active', x === b)); renderDetailBody(); }));
  renderDetailBody();
}

function tabBtn(id, label) {
  return `<button class="d-tab ${S.detailTab === id ? 'active' : ''}" data-tab="${id}">${label}</button>`;
}

function renderDetailBody() {
  const d = S.detail;
  const body = $('#d-body');
  if (!d || !body) return;
  const a = d.audit || {};
  const tab = S.detailTab;
  if (tab === 'overview') {
    const disp = (d.displays && d.displays[0]) || null;
    const info = S.infoTexts || {};
    const history = info.history || '';
    const mi = info.mameinfo || '';
    let html = `<div class="tiles">
      <div class="tile ${a.available ? 'ok' : 'bad'}"><div class="k">${T('ROM 状态')}</div><div class="v">${a.roms_good}/${a.roms_total} <small>${a.roms_bad ? T('· 坏 ') + a.roms_bad : ''}${a.audited ? '' : T('· 未校验')}</small></div></div>
      <div class="tile ${a.chds_total ? (a.chds_good >= a.chds_total ? 'ok' : 'warn') : ''}"><div class="k">${T('CHD 硬盘')}</div><div class="v">${a.chds_total ? `${a.chds_good}/${a.chds_total}` : '—'} <small>${a.chds_total ? '' : T('无')}</small></div></div>
      <div class="tile"><div class="k">${T('玩家 / 声道')}</div><div class="v">${d.players || '—'}P <small>· ${d.channels || 0} ch</small></div></div>
      <div class="tile"><div class="k">${T('显示')}</div><div class="v">${disp ? `${disp.width}×${disp.height}` : '—'} <small>${disp && disp.refresh ? '@ ' + Number(disp.refresh).toFixed(2) + 'Hz' : ''}</small></div></div>
      <div class="tile ${d.drv_status === 0 ? 'ok' : d.drv_status === 1 ? 'warn' : 'bad'}"><div class="k">${T('驱动状态')}</div><div class="v">${DRIVER_NAMES[d.drv_status] ?? '—'}</div></div>
      <div class="tile"><div class="k">${T('采样音效')}</div><div class="v">${d.has_sample ? (a.samples_ok ? T('✓ 已就绪') : T('✕ 缺失')) : '—'}</div></div>
    </div>`;
    if (d.features && d.features.length) {
      html += `<div class="sec-title">${T('特性')}</div><div class="tag-list">${d.features.map((f) => `<span class="tag">${esc(f[0])}: ${esc(f[1])}</span>`).join('')}</div>`;
    }
    if (d.softwarelists && d.softwarelists.length) {
      html += `<div class="sec-title">${T('软件列表')}</div><div class="tag-list">${d.softwarelists.map((s) => `<span class="tag">${esc(s.name)}${s.status ? ' · ' + esc(s.status) : ''}</span>`).join('')}</div>`;
    }
    if (history) {
      html += `<div class="sec-title">${T('游戏历史 (Arcade History)')}</div><div class="info-text" id="ov-history" style="max-height:260px;overflow:auto">${esc(history.slice(0, 4000))}${history.length > 4000 ? '\n…' : ''}</div>`;
      if (history.length > 4000) html += `<button class="btn ghost" id="ov-more" style="margin-top:8px;height:30px;font-size:12px">${T('展开全部')}</button>`;
    } else if (mi) {
      html += `<div class="sec-title">${T('MAME 信息')}</div><div class="info-text" style="max-height:260px;overflow:auto">${esc(mi.slice(0, 4000))}</div>`;
    }
    if (d.cloneof) html += `<div class="sec-title">${T('克隆关系')}</div><div class="kv"><div class="k">${T('原版')}</div><div class="v"><a href="#" data-goto="${esc(d.cloneof)}">${esc(d.cloneof)}</a></div>${d.romof ? `<div class="k">${T('ROM 来源')}</div><div class="v">${esc(d.romof)}</div>` : ''}${d.sampleof ? `<div class="k">${T('采样来源')}</div><div class="v">${esc(d.sampleof)}</div>` : ''}</div>`;
    body.innerHTML = html;
    const more = $('#ov-more', body);
    if (more) more.addEventListener('click', () => { $('#ov-history', body).textContent = history; more.remove(); });
    body.querySelectorAll('[data-goto]').forEach((x) => x.addEventListener('click', (e) => { e.preventDefault(); selectMachine(x.dataset.goto); }));
    return;
  }

  if (tab === 'info') {
    const info = S.infoTexts || {};
    const order = [['history', T('游戏历史 History')], ['mameinfo', T('MAME 信息 MAMEINFO')], ['command', T('出招表 Command')], ['gameinit', T('初始化设置 GameInit')], ['story', T('故事 Story')], ['sysinfo', T('系统信息 Sysinfo')], ['scores', T('高分榜 MARP Scores')]];
    let html = '';
    let any = false;
    for (const [k, label] of order) {
      const t = info[k];
      if (!t) continue;
      any = true;
      html += `<details class="info-block" ${!document.querySelector('details[data-auto]') ? 'open data-auto="1"' : ''}><summary>${label}</summary><div class="info-text">${esc(t)}</div></details>`;
    }
    if (!any) html = `<div class="muted">${T('暂无该机台的资料文本（history.xml / mameinfo.dat / command.dat 等未收录）。')}</div>`;
    body.innerHTML = html;
    return;
  }

  if (tab === 'roms') {
    const roms = d.roms || [];
    const disks = d.disks || [];
    const samples = d.samples || [];
    const ST = [
      ['✅', 'st-good', T('good：校验通过')],
      [T('坏转储'), 'st-bad', T('baddump：转储数据有误')],
      [T('无转储'), 'st-nodump', T('nodump：该 ROM 尚未被转储')],
    ];
    const stTag = (s) => {
      const [t, c, tip] = ST[s === 0 ? 0 : s === 1 ? 1 : 2];
      return `<span class="${c}" title="${tip}">${t}</span>`;
    };
    let html = `<div class="sec-title">ROM (${roms.length})</div>`;
    if (roms.length) {
      html += `<div class="rom-list">`;
      for (const r of roms) {
        let tags = '';
        if (r.merge) {
          tags += r.merge !== r.name
            ? `<span class="rom-tag" title="${T('该文件取自父集 ROM：')}${esc(r.merge)}">${T('← 父集')} ${esc(r.merge)}</span>`
            : `<span class="rom-tag" title="${T('该文件与父集同名，直接使用父集里的')}">${T('父集')}</span>`;
        }
        if (r.optional) tags += `<span class="rom-tag" title="${T('可选 ROM：缺少也能运行')}">${T('可选')}</span>`;
        html += `<div class="rom-row"><div class="rom-l1"><span class="rom-file">${esc(r.name)}</span>${tags}<span class="rom-size">${fmtSize(r.size)}</span></div><div class="rom-l2"><span class="rom-crc">${esc((r.crc || 0).toString(16).padStart(8, '0'))}</span><span class="rom-region">${esc(r.region || '')}</span>${stTag(r.status)}</div></div>`;
      }
      html += `</div>`;
      html += `<div class="rom-legend"><span class="st-good">✅</span> = ${T('校验通过')} · ${T('父集')} = ${T('取自父集的同名文件（合并集不重复存放）')} · ${T('可选')} = ${T('缺少也能运行')} · ${T('坏转储 / 无转储')} = ${T('原始转储有问题或缺失')}</div>`;
    } else html += `<div class="muted">${T('无机台 ROM（可能为设备或软件列表机台）。')}</div>`;
    if (disks.length) {
      html += `<div class="sec-title">${T('硬盘 CHD (')}${disks.length})</div><div class="rom-list">`;
      for (const k of disks) html += `<div class="rom-row"><div class="rom-l1"><span class="rom-file">${esc(k.name)}</span></div><div class="rom-l2"><span class="rom-region">${esc(k.region || '')}</span>${stTag(k.status)}</div></div>`;
      html += `</div>`;
    }
    if (samples.length) {
      html += `<div class="sec-title">${T('采样音效 (')}${samples.length})</div><div class="tag-list">${samples.map((s) => `<span class="tag">${esc(s)}</span>`).join('')}</div>`;
    }
    body.innerHTML = html;
    return;
  }

  if (tab === 'art') {
    const kinds = S.artKinds || [];
    if (!kinds.length) { body.innerHTML = `<div class="muted">${T('该机台暂无图片资源（snap / title / flyer / cabinet 等目录或 zip 中未找到）。')}</div>`; return; }
    const KIND_LABEL = { snap: T('游戏截图 Snap'), title: T('标题画面 Title'), flyer: T('宣传单 Flyer'), cabinet: T('街机框体 Cabinet'), marquee: T('灯箱 Marquee'), cpanel: T('控制面板 CPanel'), pcb: T('电路板 PCB'), cover: T('封面 Cover'), end: T('结局 End'), boss: 'Boss', logo: 'Logo', score: T('高分 Score'), versus: T('对战 Versus'), gameover: 'GameOver', select: T('选人 Select'), artpreview: T('艺术预览 Artwork'), howto: T('操作说明 HowTo'), icon: T('图标 Icon') };
    let html = '<div class="art-grid">';
    for (const k of kinds) {
      const n = Math.min(k.count || 1, 4);
      for (let i = 0; i < n; i++) {
        const url = `/api/art/${k.kind}/${encodeURIComponent(d.name)}/${i}`;
        html += `<div class="art-thumb" data-full="${url}"><img loading="lazy" src="${url}"><span>${esc(KIND_LABEL[k.kind] || k.kind)}${n > 1 ? ' #' + (i + 1) : ''}</span></div>`;
      }
    }
    html += '</div>';
    body.innerHTML = html;
    body.querySelectorAll('.art-thumb').forEach((t) => t.addEventListener('click', () => openLightbox(t.dataset.full)));
    return;
  }

  if (tab === 'details') {
    const chips = (d.chips || []).map((c) => `<span class="tag">${c.kind === 0 ? 'CPU' : 'Audio'}: ${esc(c.name)}${c.clock ? ' @ ' + (c.clock / 1e6).toFixed(4) + ' MHz' : ''}</span>`).join('');
    const ctrls = (d.controls || []).map((c) => `<span class="tag">P${c.player} ${esc(c.ctype)}${c.buttons ? ' ×' + c.buttons : ''}</span>`).join('');
    const disps = (d.displays || []).map((x) => `<span class="tag">${esc(x.dtype)} ${x.width}×${x.height} @${Number(x.refresh || 0).toFixed(2)}Hz rot ${x.rotate}</span>`).join('');
    const devs = (d.devices || []).map((x) => `<span class="tag">${esc(x)}</span>`).join('');
    const slots = (d.slots || []).map((x) => `<span class="tag">${esc(x)}</span>`).join('');
    const html = `<div class="kv">
      <div class="k">${T('ROM 名')}</div><div class="v mono">${esc(d.name)}</div>
      <div class="k">${T('英文名')}</div><div class="v">${esc(d.description || '')}</div>
      <div class="k">${T('中文名')}</div><div class="v">${esc(d.localized || '—')}</div>
      <div class="k">${T('年份')}</div><div class="v">${esc(d.year || '—')}</div>
      <div class="k">${T('厂商')}</div><div class="v">${esc(d.manufacturer || '—')}</div>
      <div class="k">${T('驱动源文件')}</div><div class="v mono">${esc(d.sourcefile || '—')}</div>
      <div class="k">${T('原版')}</div><div class="v mono">${esc(d.cloneof || '—')}</div>
      <div class="k">${T('ROM 来源')}</div><div class="v mono">${esc(d.romof || '—')}</div>
      <div class="k">${T('采样来源')}</div><div class="v mono">${esc(d.sampleof || '—')}</div>
      <div class="k">${T('标记')}</div><div class="v">${d.isbios ? 'BIOS ' : ''}${d.isdevice ? 'Device ' : ''}${d.ismechanical ? 'Mechanical ' : ''}${d.runnable ? 'Runnable' : 'UnRunnable'}</div>
      <div class="k">${T('控制')}</div><div class="v"><div class="tag-list">${ctrls || '—'}</div></div>
      <div class="k">${T('显示')}</div><div class="v"><div class="tag-list">${disps || '—'}</div></div>
      <div class="k">${T('芯片')}</div><div class="v"><div class="tag-list">${chips || '—'}</div></div>
      <div class="k">${T('设备')}</div><div class="v"><div class="tag-list">${devs || '—'}</div></div>
      <div class="k">${T('插槽')}</div><div class="v"><div class="tag-list">${slots || '—'}</div></div>
    </div>`;
    body.innerHTML = html;
    return;
  }
}

async function toggleFavorite() {
  const d = S.detail;
  if (!d) return;
  await toggleFav(d.name);
}

// star on a list row / grid card (and the detail button): lit = favourited
async function toggleFav(name) {
  if (!name) return;
  const add = !S.favSet.has(name);
  try {
    await api('/api/favorite', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name, add }) });
    if (add) S.favSet.add(name); else S.favSet.delete(name);
    if (S.detail && S.detail.name === name) {
      S.detail.favorite = add;
      const btn = $('#d-fav');
      if (btn) btn.classList.toggle('on', add);
    }
    syncFavStar(name);
    toast(add ? T('已加入收藏') : T('已取消收藏'), name, 'ok');
    loadFolders();
    if (S.folder === 'favorite' && !add) reloadList();
  } catch (e) { toast(T('收藏失败'), e.message, 'err'); }
}

/* ---------------- lightbox ---------------- */
function openLightbox(url) {
  $('#lightbox-img').src = url;
  $('#lightbox').classList.remove('hidden');
}
$('#lightbox-close').addEventListener('click', () => $('#lightbox').classList.add('hidden'));
$('#lightbox').addEventListener('click', (e) => { if (e.target.id === 'lightbox') $('#lightbox').classList.add('hidden'); });

/* ---------------- run ---------------- */
async function runMachine(name, opts = {}) {
  try {
    const r = await api('/api/run', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name, opts }) });
    toast(T('已启动 ') + name, (r.args || []).join(' '), 'ok');
    pollState();
  } catch (e) {
    toast(T('启动失败'), e.message, 'err');
  }
}

$('#btn-stop').addEventListener('click', async () => {
  try { await api('/api/stop', { method: 'POST' }); toast(T('已请求停止'), '', 'ok'); } catch (e) { toast(T('停止失败'), e.message, 'err'); }
});

function openRunAdvance(name) {
  const rd = (S.cfg && S.cfg.run_defaults) || {};
  const row = (id, label, type = 'text', val = '') => `<div class="form-row"><div class="fl">${label}</div><input id="${id}" type="${type}" value="${esc(val)}"></div>`;
  const sw = (id, label, on) => `<div class="form-row"><div class="fl">${label}</div><label class="switch"><input type="checkbox" id="${id}" ${on ? 'checked' : ''}><i></i></label></div>`;
  const html = `
  <div class="modal-head"><h3>${T('高级启动 ·')} <span class="mono" style="color:var(--accent)">${esc(name)}</span></h3><button class="icon-btn sm" onclick="closeModal()">×</button></div>
  <div class="modal-body">
    ${row('ra-state', T('存档状态 -state'), 'text', rd.state || '')}
    ${sw('ra-autosave', T('自动存档 -autosave'), rd.autosave)}
    ${sw('ra-record', T('录制输入 -record'), rd.record)}
    ${sw('ra-playback', T('回放输入 -playback'), rd.playback)}
    ${row('ra-input', T('输入目录 -input_directory'), 'text', rd.input_dir || '')}
    ${row('ra-snap', T('截图目录 -snapshot_directory'), 'text', rd.snapshot_dir || '')}
    ${row('ra-nvram', T('NVRAM 目录 -nvram_directory'), 'text', rd.nvram_dir || '')}
    ${sw('ra-mng', T('录制 MNG -mngwrite'), rd.mngwrite)}
    ${sw('ra-avi', T('录制 AVI -aviwrite'), rd.aviwrite)}
    ${sw('ra-wav', T('录制 WAV -wavwrite'), rd.wavwrite)}
    ${row('ra-software', T('软件列表项（可选，如 nes 的卡带名）'), 'text', '')}
    ${row('ra-extra', T('附加参数'), 'text', rd.extra || '')}
  </div>
  <div class="modal-foot"><button class="btn ghost" onclick="closeModal()">${T('取消')}</button><button class="btn primary" id="ra-go">${T('启动')}</button></div>`;
  const m = openModal(html);
  m.querySelector('#ra-go').addEventListener('click', () => {
    const opts = {
      state: m.querySelector('#ra-state').value.trim() || null,
      autosave: m.querySelector('#ra-autosave').checked,
      record: m.querySelector('#ra-record').checked,
      playback: m.querySelector('#ra-playback').checked,
      input_dir: m.querySelector('#ra-input').value.trim() || null,
      snapshot_dir: m.querySelector('#ra-snap').value.trim() || null,
      nvram_dir: m.querySelector('#ra-nvram').value.trim() || null,
      mngwrite: m.querySelector('#ra-mng').checked,
      aviwrite: m.querySelector('#ra-avi').checked,
      wavwrite: m.querySelector('#ra-wav').checked,
      software: m.querySelector('#ra-software').value.trim() || null,
      extra: m.querySelector('#ra-extra').value.trim() || null,
    };
    closeModal();
    runMachine(name, opts);
  });
}

/* ---------------- IPS ---------------- */
async function openIps(name) {
  let data = { patches: [] };
  try { data = await api('/api/ips/' + encodeURIComponent(name)); } catch {}
  const patches = data.patches || [];
  const list = patches.length
    ? patches.map((p) => `<div class="form-row"><div class="fl">${esc(p.title || p.file)}<small>${esc(p.file)}${p.crc ? ' · crc ' + esc(p.crc) : ''}</small></div></div>`).join('')
    : `<div class="muted">${T('在 {a} 或 {b} 中没有找到补丁文件。', { a: `<span class="mono">ips/${esc(name)}/*.ips</span>`, b: `<span class="mono">ips/${esc(name)}.dat</span>` })}</div>`;
  const html = `
  <div class="modal-head"><h3>${T('IPS 补丁 ·')} <span class="mono" style="color:var(--accent)">${esc(name)}</span></h3><button class="icon-btn sm" onclick="closeModal()">×</button></div>
  <div class="modal-body">${list}
    <div class="muted" style="margin-top:10px">${T('应用补丁会生成')} <span class="mono">ipscache/roms/${esc(name)}.zip</span>${T('，下次启动该游戏时自动以补丁版 ROM 运行（')}<span class="mono">-rompath</span> ${T('前置）。')}</div>
  </div>
  <div class="modal-foot"><button class="btn ghost" onclick="closeModal()">${T('关闭')}</button><button class="btn primary" id="ips-apply" ${patches.length ? '' : 'disabled'}>${T('应用补丁')}</button></div>`;
  const m = openModal(html);
  m.querySelector('#ips-apply').addEventListener('click', async () => {
    const btn = m.querySelector('#ips-apply');
    btn.disabled = true; btn.innerHTML = `<span class="spinner"></span> ${T('应用中…')}`;
    try {
      const r = await api('/api/ips/apply', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name }) });
      toast(T('IPS 补丁已应用'), `${T('应用')} ${r.applied} ${T('个补丁，写入')} ${r.written} ${T('个 ROM →')} ${r.zip}`, 'ok');
      closeModal();
    } catch (e) { toast(T('应用失败'), e.message, 'err'); btn.disabled = false; btn.textContent = T('应用补丁'); }
  });
}

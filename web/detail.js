/* detail panel, lightbox, launching games, IPS patches */
import { $, $$, esc, fmtSize, api, apiPost, copyText } from './util.js';
import { T } from './i18n.js';
import { S } from './state.js';
import { toast, openModal, closeModal } from './ui.js';
import { updateStatusInfo } from './status.js';
import { showDetailRating, rateDetail } from './rating.js';
import { bus } from './bus.js';

// detail-owned state (was part of the shared S / UI objects)
const detailUi = { seq: 0, tab: 'art', infoTexts: null, artKinds: null, artGroup: 'all' };

/* ---------------- selection / detail ---------------- */
export async function selectMachine(name, pre) {
  if (!name) return;
  S.selected = name;
  updateStatusInfo();
  S.detail = null;
  detailUi.infoTexts = null;
  detailUi.artKinds = null;
  detailUi.artGroup = 'all';
  detailUi.tab = 'art';
  const seq = ++detailUi.seq;
  bus.syncSelection();
  $('#detail-empty').classList.add('hidden');
  $('#detail-inner').classList.remove('hidden');
  $('#detail-inner').innerHTML = `<div style="padding:30px;display:flex;flex-direction:column;gap:12px"><div class="skeleton" style="height:150px"></div><div class="skeleton" style="height:24px;width:70%"></div><div class="skeleton" style="height:16px;width:45%"></div><div class="skeleton" style="height:90px"></div></div>`;
  try {
    const [d, info, art] = await Promise.all([
      pre && pre.name === name ? Promise.resolve(pre) : api('/api/game/' + encodeURIComponent(name)),
      api('/api/game/' + encodeURIComponent(name) + '/info').catch(() => ({})),
      api('/api/game/' + encodeURIComponent(name) + '/art').catch(() => ({ kinds: [] })),
    ]);
    if (seq !== detailUi.seq) return;
    S.detail = d;
    detailUi.infoTexts = info || {};
    detailUi.artKinds = art.kinds || [];
    renderDetail();
  } catch (e) {
    if (seq !== detailUi.seq) return;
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
  updateStatusInfo(); // the localized title is known now
  const a = d.audit || {};
  const loc = d.localized || '';
  const title = loc || d.description || d.name;
  const sub = loc ? (d.description || '') : '';
  const fav = d.favorite ? 'on' : '';

  let html = `
  <div class="d-hero">
    <img src="/api/art/title/${encodeURIComponent(d.name)}" data-dhero="${esc(d.name)}" alt="">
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
      ${d.runnable === false ? `<span class="meta-chip bad">${T('不可运行')}</span>` : (a.available ? `<span class="meta-chip ok">${T('✓ ROM 完整')}</span>` : `<span class="meta-chip bad">${T('✕ ROM 不完整')}</span>`)}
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
  $('#d-close').addEventListener('click', () => { S.selected = null; $('#detail-empty').classList.remove('hidden'); $('#detail-inner').classList.add('hidden'); bus.syncSelection(); updateStatusInfo(); });
  $('#d-fav').addEventListener('click', toggleFavorite);
  $('#d-play').addEventListener('click', () => runMachine(d.name));
  $('#d-adv').addEventListener('click', () => openRunAdvance(d.name));
  $('#d-ips').addEventListener('click', () => openIps(d.name));
  showDetailRating(d.score ?? 0);
  $('#d-rate-down').addEventListener('click', () => rateDetail(-1));
  $('#d-rate-up').addEventListener('click', () => rateDetail(1));
  $$('.d-tab', $('#detail-inner')).forEach((b) => b.addEventListener('click', () => { detailUi.tab = b.dataset.tab; $$('.d-tab', $('#detail-inner')).forEach((x) => x.classList.toggle('active', x === b)); renderDetailBody(); }));
  // paths are copy-on-click links (ROM tab / any other [data-copy] rendered inside the panel)
  $('#d-body').addEventListener('click', (e) => {
    const b = e.target.closest('[data-copy]');
    if (b) copyPath(b.dataset.copy);
  });
  renderDetailBody();
}

function tabBtn(id, label) {
  return `<button class="d-tab ${detailUi.tab === id ? 'active' : ''}" data-tab="${id}">${label}</button>`;
}

// a path rendered as a link: clicking it copies the path (no separate copy button)
function pathLink(v) {
  return `<button type="button" class="path-link" data-copy="${esc(v)}" title="${T('复制路径')}">${esc(v)}</button>`;
}
async function copyPath(v) {
  if (await copyText(v)) toast(T('已复制路径'), v, 'ok');
  else toast(T('复制失败'), '', 'err');
}

// ROM tab: fill the 「游戏文件」 row with the machine's ROM zip (found through mame.ini's rompath)
async function fillRomLocation(name, body) {
  let loc = null;
  try { loc = await api('/api/ips/' + encodeURIComponent(name)); } catch { /* leave the placeholder */ }
  if (S.selected !== name) return;
  const v = body.querySelector('#rom-loc-v');
  if (!v) return;
  if (loc && loc.game_file) {
    v.outerHTML = pathLink(loc.game_file);
  } else {
    v.textContent = T('未找到 ROM 文件（rompath 里没有这个机台的 zip）');
    v.classList.add('none');
  }
}

/* ---------------- gallery (art tab) ---------------- */
const ART_KIND_LABEL = {
  snap: T('游戏截图 Snap'), title: T('标题画面 Title'), flyer: T('宣传单 Flyer'), cabinet: T('街机框体 Cabinet'),
  marquee: T('灯箱 Marquee'), cpanel: T('控制面板 CPanel'), pcb: T('电路板 PCB'), cover: T('封面 Cover'),
  end: T('结局 End'), boss: 'Boss', logo: 'Logo', score: T('高分 Score'), versus: T('对战 Versus'),
  gameover: 'GameOver', select: T('选人 Select'), artpreview: T('艺术预览 Artwork'), howto: T('操作说明 HowTo'), icon: T('图标 Icon'),
};
// natural aspect of each asset family: cards are never cropped (object-fit: contain inside these frames)
const ART_KIND_RATIO = {
  flyer: 'r-tall', cabinet: 'r-tall', cover: 'r-tall',
  marquee: 'r-wide', logo: 'r-wide',
  icon: 'r-square',
};
const ART_GROUPS = [
  { id: 'screens', label: '画面', kinds: ['snap', 'title', 'score', 'versus', 'gameover', 'select', 'end', 'howto', 'boss'] },
  { id: 'cabinet', label: '机台', kinds: ['cabinet', 'marquee', 'cpanel', 'pcb'] },
  { id: 'print', label: '印刷', kinds: ['flyer', 'cover'] },
  { id: 'marks', label: '标识', kinds: ['icon', 'logo', 'artpreview'] },
];
const ART_GROUP_OF = {};
for (const g of ART_GROUPS) for (const k of g.kinds) ART_GROUP_OF[k] = g.id;

function artItems(kinds) {
  const count = new Map((kinds || []).map((k) => [k.kind, k.count || 0]));
  const name = S.detail ? S.detail.name : '';
  const items = [];
  const push = (kind, group) => {
    const total = Math.min(count.get(kind) || 0, 4);
    for (let i = 0; i < total; i++) {
      items.push({
        kind, i, n: total, group,
        ratio: ART_KIND_RATIO[kind] || 'r-screen',
        label: ART_KIND_LABEL[kind] || kind,
        url: `/api/art/${kind}/${encodeURIComponent(name)}/${i}`,
      });
    }
  };
  for (const g of ART_GROUPS) for (const k of g.kinds) push(k, g.id);
  for (const k of count.keys()) if (!ART_GROUP_OF[k]) push(k, 'screens');
  return items;
}

function artLabel(it) { return it.label + (it.n > 1 ? ` #${it.i + 1}` : ''); }

/* some art packs ship 32-bit .ico icons that the WebView cannot decode in <img>: rebuild the DIB by hand and swap in a PNG */
const ICO_CACHE_MAX = 64;
const icoCache = new Map(); // icon URL -> PNG data URL, or null when it cannot be decoded (LRU)
function icoCacheSet(url, val) {
  icoCache.delete(url);
  icoCache.set(url, val);
  while (icoCache.size > ICO_CACHE_MAX) icoCache.delete(icoCache.keys().next().value);
}
async function icoFallback(img, holder) {
  if (!img) return;
  const url = img.src;
  if (!url || url.startsWith('data:')) return;
  const miss = () => { if (holder && img.src === url) holder.classList.add('art-miss'); };
  if (icoCache.has(url)) {
    const png = icoCache.get(url);
    if (png) img.src = png; else miss();
    return;
  }
  const fail = () => { icoCacheSet(url, null); miss(); };
  try {
    const res = await fetch(url);
    if (!res.ok) { fail(); return; }
    const dv = new DataView(await res.arrayBuffer());
    if (dv.byteLength < 22 || dv.getUint32(0, true) !== 0x00010000) { fail(); return; }
    const n = dv.getUint16(4, true);
    let best = -1;
    let bestArea = 0;
    for (let i = 0; i < n; i++) {
      const w = dv.getUint8(6 + i * 16) || 256;
      const h = dv.getUint8(7 + i * 16) || 256;
      if (w * h > bestArea) { bestArea = w * h; best = i; }
    }
    if (best < 0) { fail(); return; }
    const bpp = dv.getUint16(6 + best * 16 + 6, true);
    const off = dv.getUint32(6 + best * 16 + 12, true);
    if (bpp !== 32 || off + 40 > dv.byteLength) { fail(); return; }
    const w = dv.getInt32(off + 4, true);
    const h = Math.abs(dv.getInt32(off + 8, true)) / 2;
    if (w <= 0 || h <= 0 || off + 40 + w * h * 4 > dv.byteLength) { fail(); return; }
    const cv = document.createElement('canvas');
    cv.width = w; cv.height = h;
    const ctx = cv.getContext('2d');
    const id = ctx.createImageData(w, h);
    const base = off + 40;
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const si = base + ((h - 1 - y) * w + x) * 4;
        const di = (y * w + x) * 4;
        id.data[di] = dv.getUint8(si + 2);
        id.data[di + 1] = dv.getUint8(si + 1);
        id.data[di + 2] = dv.getUint8(si);
        id.data[di + 3] = dv.getUint8(si + 3);
      }
    }
    ctx.putImageData(id, 0, 0);
    const png = cv.toDataURL('image/png');
    icoCacheSet(url, png);
    if (img.src === url) img.src = png; // still the same picture? (lightbox may have moved on while fetching)
  } catch (e) { fail(); }
}

function renderArtTab(body, items) {
  const groups = ART_GROUPS
    .map((g) => ({ id: g.id, label: g.label, count: items.filter((x) => x.group === g.id).length }))
    .filter((g) => g.count > 0);
  if (detailUi.artGroup !== 'all' && !groups.some((g) => g.id === detailUi.artGroup)) detailUi.artGroup = 'all';
  const shown = detailUi.artGroup === 'all' ? items : items.filter((x) => x.group === detailUi.artGroup);
  const hero = shown[0];
  const rest = shown.slice(1).map((it, k) => ({ it, i: k + 1 }));
  // the grid pairs cards two per row: keep full-width banners last so they don't leave a hole mid-grid
  const cards = [...rest.filter((x) => x.it.ratio !== 'r-wide'), ...rest.filter((x) => x.it.ratio === 'r-wide')];
  const chips = [{ id: 'all', label: '全部', count: items.length }, ...groups]
    .map((g) => `<button class="art-chip ${detailUi.artGroup === g.id ? 'active' : ''}" data-art-group="${g.id}">${esc(T(g.label))}<i>${g.count}</i></button>`)
    .join('');
  let html = `<div class="art-tab">
    <div class="art-chips">${chips}</div>
    <div class="art-hero ${hero.ratio}" data-art="0"><img src="${hero.url}" alt=""></div>
    <div class="art-hero-cap"><b>${esc(artLabel(hero))}</b><span>${T('点击放大')}</span></div>`;
  if (cards.length) {
    html += `<div class="art-masonry">${cards.map(({ it, i }) => `<figure class="art-card ${it.ratio}" data-art="${i}"><div class="art-frame"><img loading="lazy" src="${it.url}" alt=""></div><figcaption>${esc(artLabel(it))}</figcaption></figure>`).join('')}</div>`;
  }
  html += '</div>';
  body.innerHTML = html;
  body.querySelectorAll('.art-hero img, .art-frame img').forEach((im) => {
    im.addEventListener('error', () => icoFallback(im, im.parentElement), { once: true });
  });
  body.querySelectorAll('[data-art]').forEach((el) => el.addEventListener('click', () => openLightbox(shown, Number(el.dataset.art))));
  body.querySelectorAll('[data-art-group]').forEach((b) => b.addEventListener('click', () => {
    detailUi.artGroup = b.dataset.artGroup;
    renderDetailBody();
  }));
}

function renderDetailBody() {
  const d = S.detail;
  const body = $('#d-body');
  if (!d || !body) return;
  const a = d.audit || {};
  const tab = detailUi.tab;
  if (tab === 'overview') {
    const disp = (d.displays && d.displays[0]) || null;
    const info = detailUi.infoTexts || {};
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
    const info = detailUi.infoTexts || {};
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
    let html = `<div class="path-row" id="rom-loc"><span class="path-row-k">${T('游戏文件')}</span><span class="path-row-v" id="rom-loc-v">${T('查找中…')}</span></div>`;
    html += `<div class="sec-title">ROM (${roms.length})</div>`;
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
    fillRomLocation(d.name, body);
    return;
  }

  if (tab === 'art') {
    const items = artItems(detailUi.artKinds || []);
    if (!items.length) { body.innerHTML = `<div class="muted">${T('该机台暂无图片资源（snap / title / flyer / cabinet 等目录或 zip 中未找到）。')}</div>`; return; }
    renderArtTab(body, items);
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
export async function toggleFav(name) {
  if (!name) return;
  const add = !S.favSet.has(name);
  try {
    await apiPost('/api/favorite', { name, add });
    if (add) S.favSet.add(name); else S.favSet.delete(name);
    if (S.detail && S.detail.name === name) {
      S.detail.favorite = add;
      const btn = $('#d-fav');
      if (btn) btn.classList.toggle('on', add);
    }
    bus.syncFavStar(name);
    toast(add ? T('已加入收藏') : T('已取消收藏'), name, 'ok');
    bus.loadFolders();
    if (S.folder === 'favorite' && !add) bus.reloadList();
  } catch (e) { toast(T('收藏失败'), e.message, 'err'); }
}

/* ---------------- lightbox ---------------- */
const lightboxUi = { items: [], idx: 0 };
function renderLightbox() {
  const it = lightboxUi.items[lightboxUi.idx];
  if (!it) return;
  const li = $('#lightbox-img');
  li.classList.remove('art-miss');
  li.classList.toggle('pix', it.ratio === 'r-square');
  li.onerror = () => icoFallback(li, li);
  li.src = it.url;
  $('#lightbox-cap').textContent = `${lightboxUi.idx + 1} / ${lightboxUi.items.length} · ${artLabel(it)}`;
  const strip = $('#lightbox-thumbs');
  strip.querySelectorAll('button').forEach((b, k) => b.classList.toggle('active', k === lightboxUi.idx));
  const act = strip.children[lightboxUi.idx];
  if (act && act.scrollIntoView) act.scrollIntoView({ block: 'nearest', inline: 'center' });
}
function openLightbox(items, idx) {
  if (!items || !items.length) return;
  lightboxUi.items = items;
  lightboxUi.idx = Math.min(Math.max(idx || 0, 0), items.length - 1);
  const strip = $('#lightbox-thumbs');
  strip.innerHTML = items.map((it, k) => `<button type="button" class="${it.ratio === 'r-square' ? 'sq' : ''}" data-lb="${k}" title="${esc(artLabel(it))}"><img src="${it.url}" alt=""></button>`).join('');
  strip.querySelectorAll('img').forEach((im) => im.addEventListener('error', () => icoFallback(im, im.parentElement), { once: true }));
  strip.querySelectorAll('button').forEach((b) => b.addEventListener('click', (e) => {
    e.stopPropagation();
    lightboxUi.idx = Number(b.dataset.lb);
    renderLightbox();
  }));
  $('#lightbox').classList.toggle('single', items.length < 2);
  renderLightbox();
  $('#lightbox').classList.remove('hidden');
}
export function lightboxStep(d) {
  const n = lightboxUi.items.length;
  if (n < 2) return;
  lightboxUi.idx = (lightboxUi.idx + d + n) % n;
  renderLightbox();
}
export function closeLightbox() { $('#lightbox').classList.add('hidden'); }
$('#lightbox-close').addEventListener('click', closeLightbox);
$('#lightbox-prev').addEventListener('click', (e) => { e.stopPropagation(); lightboxStep(-1); });
$('#lightbox-next').addEventListener('click', (e) => { e.stopPropagation(); lightboxStep(1); });
$('#lightbox').addEventListener('click', (e) => { if (e.target.id === 'lightbox') closeLightbox(); });

/* copy the picture on screen to the system clipboard: PNG stays as is, other formats go through a canvas */
async function lightboxPngBlob() {
  const img = $('#lightbox-img');
  const src = img.currentSrc || img.src;
  if (!src) return null;
  const res = await fetch(src);
  if (!res.ok) throw new Error('HTTP ' + res.status);
  const blob = await res.blob();
  if (blob.type === 'image/png') return blob;
  const bmp = await window.createImageBitmap(blob);
  const cv = document.createElement('canvas');
  cv.width = bmp.width; cv.height = bmp.height;
  cv.getContext('2d').drawImage(bmp, 0, 0);
  return await new Promise((resolve) => cv.toBlob(resolve, 'image/png'));
}
async function copyLightboxImage() {
  try {
    const blob = await lightboxPngBlob();
    if (!blob) throw new Error(T('图片尚未加载'));
    if (!navigator.clipboard || !navigator.clipboard.write || !window.ClipboardItem) throw new Error(T('当前环境不支持写剪贴板'));
    await navigator.clipboard.write([new window.ClipboardItem({ 'image/png': blob })]);
    toast(T('已复制图片'), T('可以直接粘贴到聊天或文档里分享'), 'ok');
  } catch (e) {
    toast(T('复制失败'), `${e.message || ''} · ${T('也可以右键图片选「复制图片」')}`, 'err');
  }
}
$('#lightbox-copy').addEventListener('click', (e) => { e.stopPropagation(); copyLightboxImage(); });

// detail hero image fallback (replaces the inline onerror attribute): title -> snap -> hidden
document.addEventListener('error', (e) => {
  const img = e.target;
  if (!img || img.tagName !== 'IMG' || !img.dataset.dhero) return;
  if (img.dataset.tried) { img.style.display = 'none'; return; }
  img.dataset.tried = '1';
  img.src = '/api/art/snap/' + encodeURIComponent(img.dataset.dhero);
}, true);

/* ---------------- run ---------------- */
export async function runMachine(name, opts = {}) {
  try {
    const r = await apiPost('/api/run', { name, opts });
    toast(T('已启动 ') + name, (r.args || []).join(' '), 'ok');
    bus.pollState();
  } catch (e) {
    toast(T('启动失败'), e.message, 'err');
  }
}

$('#btn-stop').addEventListener('click', async () => {
  try { await apiPost('/api/stop'); toast(T('已请求停止'), '', 'ok'); } catch (e) { toast(T('停止失败'), e.message, 'err'); }
});

function openRunAdvance(name) {
  const rd = (S.cfg && S.cfg.run_defaults) || {};
  const row = (id, label, type = 'text', val = '') => `<div class="form-row"><div class="fl">${label}</div><input id="${id}" type="${type}" value="${esc(val)}"></div>`;
  const sw = (id, label, on) => `<div class="form-row"><div class="fl">${label}</div><label class="switch"><input type="checkbox" id="${id}" ${on ? 'checked' : ''}><i></i></label></div>`;
  const html = `
  <div class="modal-head"><h3>${T('高级启动 ·')} <span class="mono" style="color:var(--accent)">${esc(name)}</span></h3><button class="icon-btn sm" data-modal-close>×</button></div>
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
  <div class="modal-foot"><button class="btn ghost" data-modal-close>${T('取消')}</button><button class="btn primary" id="ra-go">${T('启动')}</button></div>`;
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
// One dialog for the whole patch story: where the game's ROM is, where patches live, picking a
// downloaded .ips (saved into MAME's ips/<machine>/ folder), applying, reverting and launching.
async function openIps(name) {
  let data = { patches: [], game_file: '', ips_dir: '', cache_zip: '' };
  try { data = await api('/api/ips/' + encodeURIComponent(name)); } catch { /* empty dialog */ }
  const st = {
    patches: data.patches || [],
    game_file: data.game_file || '',
    ips_dir: data.ips_dir || '',
    cache_zip: data.cache_zip || '',
    pending: null,
  };
  const html = `
  <div class="modal-head"><h3>${T('IPS 补丁 ·')} <span class="mono" style="color:var(--accent)">${esc(name)}</span></h3><button class="icon-btn sm" data-modal-close>×</button></div>
  <div class="modal-body">
    <p class="ips-lead">${T('IPS 补丁是玩家制作的改版 / 汉化补丁（.ips 文件）。点「选择补丁文件…」选中下载好的补丁，再点「应用补丁」：会自动放进 MAME 的 ips 目录并生成补丁版 ROM，下次启动自动生效。')}</p>
    ${st.game_file
      ? `<div class="path-row"><span class="path-row-k">${T('游戏文件')}</span>${pathLink(st.game_file)}</div>`
      : `<div class="path-row"><span class="path-row-k">${T('游戏文件')}</span><span class="path-row-v none">${T('未找到 ROM 文件（rompath 里没有这个机台的 zip）')}</span></div>`}
    ${st.ips_dir ? `<div class="path-row"><span class="path-row-k">${T('补丁目录')}</span>${pathLink(st.ips_dir)}</div>` : ''}
    <div class="ips-list" id="ips-list"></div>
    <div class="ips-picked hidden" id="ips-picked"></div>
    <div class="ips-note hidden" id="ips-note"></div>
  </div>
  <div class="modal-foot">
    <button class="btn ghost" data-modal-close>${T('关闭')}</button>
    <button class="btn ghost hidden" id="ips-clear">${T('还原原版')}</button>
    <button class="btn ghost" id="ips-pick">${T('选择补丁文件…')}</button>
    <button class="btn primary" id="ips-apply" disabled>${T('应用补丁')}</button>
    <button class="btn primary hidden" id="ips-run">${T('立即启动')}</button>
  </div>
  <input type="file" id="ips-file" accept=".ips" hidden>`;
  const m = openModal(html);
  const listEl = m.querySelector('#ips-list'), pickedEl = m.querySelector('#ips-picked'), noteEl = m.querySelector('#ips-note');
  const applyBtn = m.querySelector('#ips-apply'), clearBtn = m.querySelector('#ips-clear'), runBtn = m.querySelector('#ips-run'), fileInp = m.querySelector('#ips-file');
  const render = () => {
    listEl.innerHTML = st.patches.length
      ? st.patches.map((p) => {
        const name = p.title || p.file;
        const sub = [p.title && p.title !== p.file ? p.file : '', p.crc ? 'crc ' + p.crc : ''].filter(Boolean).join(' · ');
        return `<div class="ips-item"><b>${esc(name)}</b>${sub ? `<small>${esc(sub)}</small>` : ''}</div>`;
      }).join('')
      : `<div class="muted">${T('还没有补丁文件：点下面的「选择补丁文件…」选一个下载好的 .ips 补丁。')}</div>`;
    pickedEl.classList.toggle('hidden', !st.pending);
    pickedEl.innerHTML = st.pending ? `${T('已选择：')}<b>${esc(st.pending.name)}</b> <span class="muted">${fmtSize(st.pending.size)}</span>` : '';
    noteEl.classList.toggle('hidden', !st.cache_zip);
    noteEl.innerHTML = st.cache_zip ? `${T('补丁版 ROM 已生效：')}<span class="mono">${esc(st.cache_zip)}</span>` : '';
    clearBtn.classList.toggle('hidden', !st.cache_zip);
    runBtn.classList.toggle('hidden', !st.cache_zip);
    applyBtn.classList.toggle('hidden', !!st.cache_zip && !st.pending);
    applyBtn.disabled = !(st.patches.length || st.pending);
  };
  render();
  m.addEventListener('click', (e) => {
    const b = e.target.closest('[data-copy]');
    if (b) copyPath(b.dataset.copy);
  });
  m.querySelector('#ips-pick').addEventListener('click', () => fileInp.click());
  fileInp.addEventListener('change', () => {
    st.pending = fileInp.files && fileInp.files[0] ? fileInp.files[0] : null;
    render();
  });
  applyBtn.addEventListener('click', async () => {
    applyBtn.disabled = true; applyBtn.innerHTML = `<span class="spinner"></span> ${T('应用中…')}`;
    try {
      if (st.pending) {
        const q = 'name=' + encodeURIComponent(name) + '&filename=' + encodeURIComponent(st.pending.name);
        const r = await fetch('/api/ips/import?' + q, { method: 'POST', body: st.pending });
        if (!r.ok) {
          let msg = r.status + ' ' + r.statusText;
          try { const j = await r.json(); if (j.error) msg = j.error; } catch { /* not json */ }
          throw new Error(msg);
        }
        st.pending = null; fileInp.value = '';
        const fresh = await api('/api/ips/' + encodeURIComponent(name));
        st.patches = fresh.patches || []; st.cache_zip = fresh.cache_zip || '';
      }
      const r = await apiPost('/api/ips/apply', { name });
      st.cache_zip = r.zip || '';
      toast(T('IPS 补丁已应用'), `${T('应用')} ${r.applied} ${T('个补丁，写入')} ${r.written} ${T('个 ROM →')} ${r.zip}`, 'ok');
    } catch (e) { toast(T('应用失败'), e.message, 'err'); }
    applyBtn.innerHTML = T('应用补丁');
    render();
  });
  clearBtn.addEventListener('click', async () => {
    clearBtn.disabled = true;
    try {
      await apiPost('/api/ips/clear', { name });
      st.cache_zip = '';
      toast(T('已还原原版'), T('下次启动会运行原始 ROM'), 'ok');
    } catch (e) { toast(T('还原失败'), e.message, 'err'); }
    clearBtn.disabled = false;
    render();
  });
  runBtn.addEventListener('click', () => { closeModal(); runMachine(name); });
}

Object.assign(bus, { selectMachine, runMachine, toggleFav, closeLightbox, lightboxStep });

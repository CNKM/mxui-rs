/* random hero card and the 好玩度 ratings */
import { $, esc, fmtNum, api, apiPost } from './util.js';
import { T } from './i18n.js';
import { S } from './state.js';
import { toast } from './ui.js';
import { onState } from './hooks.js';
import { runMachine, selectMachine } from './detail.js';

// hero-owned state (was part of the shared S / UI objects)
const heroUi = {
  seq: 0,          // only the newest loadHero() call may touch the hero card
  abort: null,     // cancels the in-flight pick when a newer loadHero() starts
  name: null,
  data: null,
  lastMachine: '',
  lastRun: { name: '', title: '' }, // localized title of the last run machine
  statsSig: '',
};

// current list context (folder + search text + filters), used by 随机 and by the hero while searching
function contextParams() {
  const p = new URLSearchParams();
  p.set('folder', S.folder);
  if (S.q.trim()) p.set('q', S.q.trim());
  p.set('mt', S.filters.mt); p.set('rt', S.filters.rt); p.set('ds', S.filters.ds); p.set('ct', S.filters.ct);
  p.set('me', S.filters.me); p.set('st', S.filters.st); p.set('chd', S.filters.chd);
  return p;
}

/* ---- hero stat tiles ---- */
// last run machine: remember its localized title so the tile shows a real name, not the ROM id
async function resolveLastRunTitle(name, heroData, heroName) {
  if (!name) return '';
  if (heroData && heroName === name) {
    heroUi.lastRun.name = name;
    heroUi.lastRun.title = heroData.localized || heroData.description || heroData.name || name;
    return heroUi.lastRun.title;
  }
  if (heroUi.lastRun.name === name && heroUi.lastRun.title) return heroUi.lastRun.title;
  try {
    const d = await api('/api/game/' + encodeURIComponent(name));
    heroUi.lastRun.name = name;
    heroUi.lastRun.title = d.localized || d.description || d.name || name;
  } catch (e) {
    heroUi.lastRun.name = name;
    heroUi.lastRun.title = name;
  }
  return heroUi.lastRun.title;
}
export function renderHeroStats() {
  const el = $('#hero-stats');
  if (!el) return;
  const st = S.info || {};
  const last = (st.config && st.config.last_machine) || '';
  const favCount = S.folders.find((f) => f.id === 'favorite')?.count || 0;
  const availCount = S.folders.find((f) => f.id === 'available')?.count || 0;
  const title = last ? ((heroUi.lastRun.name === last && heroUi.lastRun.title) ? heroUi.lastRun.title : last) : '';
  const sig = [st.machine_count, availCount, favCount, last, title].join('|');
  if (heroUi.statsSig === sig) return; // nothing changed: keep the DOM untouched
  heroUi.statsSig = sig;
  // the last-run tile is a button: clicking it launches that machine right away
  const lastTile = last
    ? `<button type="button" class="stat-tile clickable last-run" data-run="${esc(last)}" title="${esc(T('点击直接运行上次玩过的机台') + ' · ' + last)}"><span>${T('上次运行')}</span><b class="stat-name">${esc(title)}</b></button>`
    : `<div class="stat-tile last-run"><span>${T('上次运行')}</span><b class="stat-name">—</b></div>`;
  el.innerHTML = `
    <div class="stat-tile hot"><span>${T('机台总数')}</span><b>${fmtNum(st.machine_count)}</b></div>
    <div class="stat-tile"><span>${T('可运行')}</span><b>${fmtNum(availCount)}</b></div>
    <div class="stat-tile"><span>${T('收藏')}</span><b>${fmtNum(favCount)}</b></div>
    ${lastTile}`;
}
// the 上次运行 tile follows config.last_machine (changes right after a game is launched)
onState((st) => {
  const lm = (st.config && st.config.last_machine) || '';
  if (heroUi.lastMachine === lm) return;
  heroUi.lastMachine = lm;
  if (!lm) { heroUi.lastRun.name = ''; heroUi.lastRun.title = ''; renderHeroStats(); return; }
  resolveLastRunTitle(lm, heroUi.data, heroUi.name).then(() => renderHeroStats()).catch(() => renderHeroStats());
});

export async function loadHero() {
  const seq = ++heroUi.seq;
  if (heroUi.abort) { try { heroUi.abort.abort(); } catch (e) { /* ignore */ } }
  const ac = new AbortController();
  heroUi.abort = ac;
  const opts = { signal: ac.signal };
  $('#hero').classList.remove('hidden');
  // a new pick is on its way: the game still shown on the card must not be launchable
  const playBtn = $('#hero-play');
  playBtn.disabled = true;
  try {
    // No search: prefer a playable machine with full ROMs so the hero has art.
    // Searching: pick from the current search/filter result set, so the hero stays relevant and
    // never needs to hide while typing.
    let r;
    if (S.q.trim()) {
      r = await api('/api/random?' + contextParams().toString(), opts);
      if (seq !== heroUi.seq) return;
      if (!r.name) { $('#hero').classList.add('hidden'); heroUi.name = null; return; }
    } else {
      const rf = (S.folder === 'all' || S.folder === 'available') ? 'available' : S.folder;
      r = await api('/api/random?folder=' + encodeURIComponent(rf), opts);
      if (seq !== heroUi.seq) return;
      if (!r.name && rf !== S.folder) {
        r = await api('/api/random?folder=' + encodeURIComponent(S.folder), opts);
        if (seq !== heroUi.seq) return;
      }
    }
    const name = r.name;
    if (!name) { $('#hero-title').textContent = T('暂无游戏'); heroUi.name = null; return; }
    heroUi.name = name;
    showHeroRating(r.score ?? 5);
    const d = await api('/api/game/' + encodeURIComponent(name), opts);
    if (seq !== heroUi.seq) return;
    heroUi.data = d;
    const loc = d.localized || '';
    const title = loc || d.description || d.name;
    const sub = loc ? (d.description || '') : '';
    const titleEl = $('#hero-title'), subEl = $('#hero-sub');
    titleEl.textContent = title;
    titleEl.title = title; // the title clamps to two lines: hover shows the full name
    subEl.textContent = sub;
    subEl.title = sub;
    // a machine flagged not runnable (devices) has no ROM completeness / driver-status chip
    const runnable = d.runnable !== false;
    $('#hero-meta').innerHTML = [
      `<span class="meta-chip accent mono">${esc(d.name)}</span>`,
      `<span class="meta-chip"><b>${esc(d.year || '----')}</b></span>`,
      `<span class="meta-chip">${esc(d.manufacturer || T('未知厂商'))}</span>`,
      runnable
        ? (d.audit && d.audit.available ? `<span class="meta-chip ok">${T('✓ 可运行')}</span>` : `<span class="meta-chip bad">${T('✕ ROM 不完整')}</span>`)
        : `<span class="meta-chip bad">${T('不可运行')}</span>`,
      d.players ? `<span class="meta-chip">${d.players}P</span>` : '',
      runnable ? (d.drv_status === 0 ? '<span class="meta-chip ok">Good</span>' : d.drv_status === 1 ? '<span class="meta-chip warn">Imperfect</span>' : '<span class="meta-chip bad">Preliminary</span>') : '',
    ].filter(Boolean).join('');
    const artUrl = `/api/art/title/${encodeURIComponent(name)}`;
    const artEl = $('#hero-art');
    const probe = new Image();
    probe.onload = () => { if (heroUi.name === name) artEl.style.backgroundImage = `url("${artUrl}")`; };
    probe.onerror = () => {
      const snap = new Image();
      snap.onload = () => { if (heroUi.name === name) artEl.style.backgroundImage = `url("/api/art/snap/${encodeURIComponent(name)}")`; };
      snap.onerror = () => { artEl.style.backgroundImage = ''; };
      snap.src = `/api/art/snap/${encodeURIComponent(name)}`;
    };
    probe.src = artUrl;
    const st = S.info || {};
    const last = (st.config && st.config.last_machine) || '';
    if (last) await resolveLastRunTitle(last, d, name);
    if (seq !== heroUi.seq) return;
    renderHeroStats();
    // every successful random pick opens its details right away (skip when that machine is already shown,
    // so re-picking it does not reset the detail tab)
    if (S.selected !== name) selectMachine(name, d);
  } catch (e) { /* ignore */ } finally {
    if (seq === heroUi.seq) playBtn.disabled = false;
  }
}
$('#hero-play').addEventListener('click', () => { if (heroUi.name) runMachine(heroUi.name); });
$('#hero-shuffle').addEventListener('click', () => loadHero());
// the whole featured card is a shortcut to the machine's details; only its buttons keep their own action
$('#hero').addEventListener('click', (e) => {
  if (e.target.closest('button')) return;
  if (heroUi.name) selectMachine(heroUi.name);
});
// the 上次运行 tile launches the last run machine directly
$('#hero-stats').addEventListener('click', (e) => {
  const t = e.target.closest('[data-run]');
  if (t) runMachine(t.dataset.run);
});

function showDetailRating(score) {
  const el = $('#d-rate-score');
  if (!el) return;
  el.textContent = score;
  el.classList.toggle('hi', score > 0);
  el.classList.toggle('lo', score < 0);
  $('#d-rate-down').disabled = score <= -10;
  $('#d-rate-up').disabled = score >= 10;
}
async function rateDetail(delta) {
  if (!S.detail) return;
  const name = S.detail.name;
  try {
    const r = await apiPost('/api/random/rate', { name, delta });
    if (r.ok) {
      S.detail.score = r.score;
      showDetailRating(r.score);
      if (heroUi.name === name) showHeroRating(r.score);
      toast(`${T('好玩度')} ${r.score}`, r.score > 0 ? T('越高，随机精选越容易抽到它') : r.score < 0 ? T('越低，随机到的概率越低') : T('默认（0）'), 'ok');
      const row = document.querySelector(`#list-items [data-name="${CSS.escape(name)}"]`);
      if (row) updateRowRating(row, r.score);
    }
  } catch (e) { toast(T('调整失败'), e.message, 'err'); }
}
// keep the row's 好玩度 badge in sync without touching the ROM / driver badges
function updateRowRating(row, score) {
  const badges = row.querySelector('.row-badges');
  if (!badges) return;
  const cur = badges.querySelector('.badge.rate');
  if (score === 0) { if (cur) cur.remove(); return; }
  const cls = 'badge rate ' + (score > 0 ? 'ok' : 'bad');
  const text = `${T('好玩度')} ${score}`;
  const title = T('好玩度 {n}（-10 ~ 10）', { n: score });
  if (cur) { cur.className = cls; cur.title = title; cur.textContent = text; return; }
  const el = document.createElement('span');
  el.className = cls; el.title = title; el.textContent = text;
  const dot = badges.querySelector('.ds-dot, .badge.rom, .badge.norun'); // order: 已玩, 好玩度, 驱动点, 不可运行 / ROM, …
  if (dot) badges.insertBefore(el, dot); else badges.appendChild(el);
}
function showHeroRating(score) {
  const el = $('#rate-score');
  el.textContent = score;
  el.classList.toggle('hi', score > 0);
  el.classList.toggle('lo', score < 0);
  $('#rate-down').disabled = score <= -10;
  $('#rate-up').disabled = score >= 10;
}
async function rateHero(delta) {
  if (!heroUi.name) return;
  try {
    const r = await apiPost('/api/random/rate', { name: heroUi.name, delta });
    if (r.ok) {
      showHeroRating(r.score);
      toast(`${T('好玩度')} ${r.score}`, r.score > 0 ? T('越高，随机精选越容易抽到它') : r.score < 0 ? T('越低，随机到的概率越低') : T('默认（0）'), 'ok');
    }
  } catch (e) { toast(T('调整失败'), e.message, 'err'); }
}
$('#rate-down').addEventListener('click', () => rateHero(-1));
$('#rate-up').addEventListener('click', () => rateHero(1));

export { showDetailRating, rateDetail };

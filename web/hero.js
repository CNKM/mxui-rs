/* random hero card (the 好玩度 rating controls live in rating.js) */
import { $, esc, fmtNum, api } from './util.js';
import { T } from './i18n.js';
import { S } from './state.js';
import { toast } from './ui.js';
import { onState } from './hooks.js';
import { bus } from './bus.js';
import { showHeroRating, setHeroRatingName } from './rating.js';

// hero-owned state (was part of the shared S / UI objects)
const heroUi = {
  seq: 0,          // only the newest loadHero() call may touch the hero card
  abort: null,     // cancels the in-flight pick when a newer loadHero() starts
  name: null,
  data: null,
  lastMachine: '',
  lastRun: { name: '', title: '' }, // localized title of the last run machine
  lastRunSeq: 0,   // only the newest last-run title lookup may write the cache
  statsSig: '',
};

// current list context (folder + search text + filters + global exclusions)
function contextParams() {
  const p = new URLSearchParams();
  p.set('folder', S.folder);
  if (S.q.trim()) p.set('q', S.q.trim());
  p.set('mt', S.filters.mt); p.set('rt', S.filters.rt); p.set('ds', S.filters.ds); p.set('ct', S.filters.ct);
  p.set('me', S.filters.me); p.set('st', S.filters.st); p.set('chd', S.filters.chd);
  if (S.excluded.length) p.set('ex', JSON.stringify(S.excluded));
  return p;
}
// plain mode (no search): only the folder + exclusions, so the server keeps its curated pick
function plainParams(folder) {
  const p = new URLSearchParams();
  p.set('folder', folder);
  if (S.excluded.length) p.set('ex', JSON.stringify(S.excluded));
  return p;
}

/* ---- hero stat tiles ---- */
// last run machine: remember its localized title so the tile shows a real name, not the ROM id.
// Every call takes a token; a slow response that is no longer the newest one must not write.
async function resolveLastRunTitle(name, heroData, heroName) {
  const seq = ++heroUi.lastRunSeq;
  if (!name) return '';
  if (heroData && heroName === name) {
    const title = heroData.localized || heroData.description || heroData.name || name;
    if (seq === heroUi.lastRunSeq) { heroUi.lastRun.name = name; heroUi.lastRun.title = title; }
    return title;
  }
  if (heroUi.lastRun.name === name && heroUi.lastRun.title) return heroUi.lastRun.title;
  let title = name;
  try {
    const d = await api('/api/game/' + encodeURIComponent(name));
    title = d.localized || d.description || d.name || name;
  } catch (e) { /* keep the ROM name */ }
  if (seq === heroUi.lastRunSeq) { heroUi.lastRun.name = name; heroUi.lastRun.title = title; }
  return title;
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
    <div class="stat-tile ok"><span>${T('ROM 完整')}</span><b>${fmtNum(availCount)}</b></div>
    <div class="stat-tile star"><span>${T('收藏')}</span><b>${fmtNum(favCount)}</b></div>
    ${lastTile}`;
}
// the 上次运行 tile follows config.last_machine (changes right after a game is launched)
onState((st) => {
  const lm = (st.config && st.config.last_machine) || '';
  if (heroUi.lastMachine === lm) return;
  heroUi.lastMachine = lm;
  if (!lm) {
    heroUi.lastRunSeq++; // cancel any in-flight title lookup
    heroUi.lastRun.name = '';
    heroUi.lastRun.title = '';
    renderHeroStats();
    return;
  }
  resolveLastRunTitle(lm, heroUi.data, heroUi.name).then(() => renderHeroStats()).catch(() => renderHeroStats());
});

// clear the card (empty result / failed request): no stale title, meta or art, and the play
// button stays disabled because there is no machine to launch
function showHeroEmpty(msg) {
  heroUi.name = null;
  heroUi.data = null;
  setHeroRatingName(null);
  const titleEl = $('#hero-title'), subEl = $('#hero-sub');
  titleEl.textContent = msg;
  titleEl.title = msg;
  subEl.textContent = '';
  subEl.title = '';
  $('#hero-meta').innerHTML = '';
  $('#hero-art').style.backgroundImage = '';
}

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
      if (!r.name) { $('#hero').classList.add('hidden'); showHeroEmpty(T('暂无游戏')); return; }
    } else {
      const rf = (S.folder === 'all' || S.folder === 'available') ? 'available' : S.folder;
      r = await api('/api/random?' + plainParams(rf).toString(), opts);
      if (seq !== heroUi.seq) return;
      if (!r.name && rf !== S.folder) {
        r = await api('/api/random?' + plainParams(S.folder).toString(), opts);
        if (seq !== heroUi.seq) return;
      }
    }
    const name = r.name;
    if (!name) { showHeroEmpty(T('暂无游戏')); return; }
    // Fetch the detail BEFORE committing the new machine to the card: when this fails the card
    // shows a failed state instead of the previous game's title/meta with the new launch target.
    let d;
    try {
      d = await api('/api/game/' + encodeURIComponent(name), opts);
    } catch (e) {
      if (seq !== heroUi.seq) return;
      showHeroEmpty(T('加载失败'));
      toast(T('加载失败'), (e && e.message) || '', 'err');
      return;
    }
    if (seq !== heroUi.seq) return;
    heroUi.name = name;
    heroUi.data = d;
    setHeroRatingName(name);
    showHeroRating(r.score ?? 5);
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
        ? (d.audit && d.audit.available ? `<span class="meta-chip ok">${T('✓ ROM 完整')}</span>` : `<span class="meta-chip bad">${T('✕ ROM 不完整')}</span>`)
        : `<span class="meta-chip bad">${T('不可运行')}</span>`,
      d.players ? `<span class="meta-chip">${d.players}P</span>` : '',
      runnable ? (d.drv_status === 0 ? '<span class="meta-chip ok">Good</span>' : d.drv_status === 1 ? '<span class="meta-chip warn">Imperfect</span>' : '<span class="meta-chip bad">Preliminary</span>') : '',
    ].filter(Boolean).join('');
    const artUrl = `/api/art/title/${encodeURIComponent(name)}`;
    const artEl = $('#hero-art');
    artEl.style.backgroundImage = ''; // drop the previous machine's art while the new one probes
    const probe = new Image();
    probe.onload = () => { if (heroUi.name === name) artEl.style.backgroundImage = `url("${artUrl}")`; };
    probe.onerror = () => {
      const snap = new Image();
      snap.onload = () => { if (heroUi.name === name) artEl.style.backgroundImage = `url("/api/art/snap/${encodeURIComponent(name)}")`; };
      snap.onerror = () => { if (heroUi.name === name) artEl.style.backgroundImage = ''; };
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
    if (S.selected !== name) bus.selectMachine(name, d);
  } catch (e) {
    if (seq !== heroUi.seq) return;
    showHeroEmpty(T('加载失败'));
  } finally {
    // only a committed, still-current card may be launched
    if (seq === heroUi.seq) playBtn.disabled = !(heroUi.name && heroUi.data);
  }
}
$('#hero-play').addEventListener('click', () => { if (heroUi.name) bus.runMachine(heroUi.name); });
$('#hero-shuffle').addEventListener('click', () => loadHero());
// the whole featured card is a shortcut to the machine's details; only its buttons keep their own action
$('#hero').addEventListener('click', (e) => {
  if (e.target.closest('button')) return;
  if (heroUi.name) bus.selectMachine(heroUi.name);
});
// the 上次运行 tile launches the last run machine directly
$('#hero-stats').addEventListener('click', (e) => {
  const t = e.target.closest('[data-run]');
  if (t) bus.runMachine(t.dataset.run);
});

Object.assign(bus, { loadHero, renderHeroStats });

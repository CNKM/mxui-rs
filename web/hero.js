'use strict';
/* random hero card and the 好玩度 ratings */
/* ---------------- hero ---------------- */
// current list context (folder + search text + filters), used by 随机 and by the hero while searching
function contextParams() {
  const p = new URLSearchParams();
  p.set('folder', S.folder);
  if (S.q.trim()) p.set('q', S.q.trim());
  p.set('mt', S.filters.mt); p.set('rt', S.filters.rt); p.set('ds', S.filters.ds); p.set('ct', S.filters.ct);
  p.set('me', S.filters.me); p.set('st', S.filters.st); p.set('chd', S.filters.chd);
  return p;
}
async function loadHero() {
  const seq = ++UI.heroSeq;
  if (UI.heroAbort) { try { UI.heroAbort.abort(); } catch (e) { /* ignore */ } }
  const ac = new AbortController();
  UI.heroAbort = ac;
  const opts = { signal: ac.signal };
  $('#hero').classList.remove('hidden');
  // a new pick is on its way: the game still shown on the card must not be launchable
  const playBtn = $('#hero-play'), detailBtn = $('#hero-detail');
  playBtn.disabled = true;
  detailBtn.disabled = true;
  try {
    // No search: prefer a playable machine with full ROMs so the hero has art.
    // Searching: pick from the current search/filter result set, so the hero stays relevant and
    // never needs to hide while typing.
    let r;
    if (S.q.trim()) {
      r = await api('/api/random?' + contextParams().toString(), opts);
      if (seq !== UI.heroSeq) return;
      if (!r.name) { $('#hero').classList.add('hidden'); S.heroName = null; return; }
    } else {
      const rf = (S.folder === 'all' || S.folder === 'available') ? 'available' : S.folder;
      r = await api('/api/random?folder=' + encodeURIComponent(rf), opts);
      if (seq !== UI.heroSeq) return;
      if (!r.name && rf !== S.folder) {
        r = await api('/api/random?folder=' + encodeURIComponent(S.folder), opts);
        if (seq !== UI.heroSeq) return;
      }
    }
    const name = r.name;
    if (!name) { $('#hero-title').textContent = T('暂无游戏'); S.heroName = null; return; }
    S.heroName = name;
    showHeroRating(r.score ?? 5);
    const d = await api('/api/game/' + encodeURIComponent(name), opts);
    if (seq !== UI.heroSeq) return;
    S.hero = d;
    const loc = d.localized || '';
    $('#hero-title').textContent = loc || d.description || d.name;
    $('#hero-sub').textContent = loc ? (d.description || '') : '';
    $('#hero-meta').innerHTML = [
      `<span class="meta-chip accent mono">${esc(d.name)}</span>`,
      `<span class="meta-chip"><b>${esc(d.year || '----')}</b></span>`,
      `<span class="meta-chip">${esc(d.manufacturer || T('未知厂商'))}</span>`,
      d.audit && d.audit.available ? `<span class="meta-chip ok">${T('✓ 可运行')}</span>` : `<span class="meta-chip bad">${T('✕ ROM 不完整')}</span>`,
      d.players ? `<span class="meta-chip">${d.players}P</span>` : '',
      d.drv_status === 0 ? '<span class="meta-chip ok">Good</span>' : d.drv_status === 1 ? '<span class="meta-chip warn">Imperfect</span>' : '<span class="meta-chip bad">Preliminary</span>',
    ].filter(Boolean).join('');
    const artUrl = `/api/art/title/${encodeURIComponent(name)}`;
    const artEl = $('#hero-art');
    const probe = new Image();
    probe.onload = () => { if (S.heroName === name) artEl.style.backgroundImage = `url("${artUrl}")`; };
    probe.onerror = () => {
      const snap = new Image();
      snap.onload = () => { if (S.heroName === name) artEl.style.backgroundImage = `url("/api/art/snap/${encodeURIComponent(name)}")`; };
      snap.onerror = () => { artEl.style.backgroundImage = ''; };
      snap.src = `/api/art/snap/${encodeURIComponent(name)}`;
    };
    probe.src = artUrl;
    const st = S.info || {};
    const favCount = S.folders.find((f) => f.id === 'favorite')?.count || 0;
    const availCount = S.folders.find((f) => f.id === 'available')?.count || 0;
    $('#hero-stats').innerHTML = `
      <div class="stat-tile hot"><span>${T('机台总数')}</span><b>${fmtNum(st.machine_count)}</b></div>
      <div class="stat-tile"><span>${T('可运行')}</span><b>${fmtNum(availCount)}</b></div>
      <div class="stat-tile"><span>${T('收藏')}</span><b>${fmtNum(favCount)}</b></div>
      <div class="stat-tile"><span>${T('上次运行')}</span><b style="font-size:12px">${esc((st.config && st.config.last_machine) || '—')}</b></div>`;
  } catch (e) { /* ignore */ } finally {
    if (seq === UI.heroSeq) { playBtn.disabled = false; detailBtn.disabled = false; }
  }
}
$('#hero-play').addEventListener('click', () => { if (S.heroName) runMachine(S.heroName); });
$('#hero-detail').addEventListener('click', () => { if (S.heroName) selectMachine(S.heroName); });
$('#hero-shuffle').addEventListener('click', () => loadHero());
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
    const r = await api('/api/random/rate', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name, delta }) });
    if (r.ok) {
      S.detail.score = r.score;
      showDetailRating(r.score);
      if (S.heroName === name) showHeroRating(r.score);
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
  const dot = badges.querySelector('.dot'); // order: 已玩, 好玩度, 驱动点, ROM, …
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
  if (!S.heroName) return;
  try {
    const r = await api('/api/random/rate', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name: S.heroName, delta }) });
    if (r.ok) {
      showHeroRating(r.score);
      toast(`${T('好玩度')} ${r.score}`, r.score > 0 ? T('越高，随机精选越容易抽到它') : r.score < 0 ? T('越低，随机到的概率越低') : T('默认（0）'), 'ok');
    }
  } catch (e) { toast(T('调整失败'), e.message, 'err'); }
}
$('#rate-down').addEventListener('click', () => rateHero(-1));
$('#rate-up').addEventListener('click', () => rateHero(1));

// behave like a native app window: no browser right-click menu (inputs keep it for copy/paste)
document.addEventListener('contextmenu', (e) => {
  const t = e.target;
  if (t && t.closest && t.closest('input, textarea, [contenteditable="true"]')) return;
  e.preventDefault();
});

// WebView2 cannot open new windows, so any external http(s) link goes to the system browser
document.addEventListener('click', (e) => {
  const a = e.target && e.target.closest ? e.target.closest('a[href^="http://"], a[href^="https://"]') : null;
  if (!a) return;
  e.preventDefault();
  fetch('/api/open-url?u=' + encodeURIComponent(a.href)).catch(() => {});
});

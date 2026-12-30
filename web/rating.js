/* rating.js - 好玩度 controls shared by the hero card and the detail panel.
   Kept free of hero/detail imports so neither module has to import the other. */
import { $, apiPost } from './util.js';
import { T } from './i18n.js';
import { S } from './state.js';
import { toast } from './ui.js';

const ratingUi = { heroName: null };
export function setHeroRatingName(name) { ratingUi.heroName = name || null; }

export function showHeroRating(score) {
  const el = $('#rate-score');
  if (!el) return;
  el.textContent = score;
  el.classList.toggle('hi', score > 0);
  el.classList.toggle('lo', score < 0);
  $('#rate-down').disabled = score <= -10;
  $('#rate-up').disabled = score >= 10;
}
export function showDetailRating(score) {
  const el = $('#d-rate-score');
  if (!el) return;
  el.textContent = score;
  el.classList.toggle('hi', score > 0);
  el.classList.toggle('lo', score < 0);
  $('#d-rate-down').disabled = score <= -10;
  $('#d-rate-up').disabled = score >= 10;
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
export async function rateDetail(delta) {
  if (!S.detail) return;
  const name = S.detail.name;
  try {
    const r = await apiPost('/api/random/rate', { name, delta });
    if (r.ok) {
      S.detail.score = r.score;
      showDetailRating(r.score);
      if (ratingUi.heroName === name) showHeroRating(r.score);
      toast(`${T('好玩度')} ${r.score}`, r.score > 0 ? T('越高，随机精选越容易抽到它') : r.score < 0 ? T('越低，随机到的概率越低') : T('默认（0）'), 'ok');
      const row = document.querySelector(`#list-items [data-name="${CSS.escape(name)}"]`);
      if (row) updateRowRating(row, r.score);
    }
  } catch (e) { toast(T('调整失败'), e.message, 'err'); }
}
async function rateHero(delta) {
  if (!ratingUi.heroName) return;
  try {
    const r = await apiPost('/api/random/rate', { name: ratingUi.heroName, delta });
    if (r.ok) {
      showHeroRating(r.score);
      toast(`${T('好玩度')} ${r.score}`, r.score > 0 ? T('越高，随机精选越容易抽到它') : r.score < 0 ? T('越低，随机到的概率越低') : T('默认（0）'), 'ok');
    }
  } catch (e) { toast(T('调整失败'), e.message, 'err'); }
}
$('#rate-down').addEventListener('click', () => rateHero(-1));
$('#rate-up').addEventListener('click', () => rateHero(1));

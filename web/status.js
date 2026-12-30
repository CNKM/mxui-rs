/* status.js - right side of the status bar: result count + the selected machine */
import { $, fmtNum } from './util.js';
import { T } from './i18n.js';
import { S } from './state.js';

export function updateStatusInfo() {
  const el = $('#status-info');
  if (!el) return;
  const parts = [];
  if (S.total != null) parts.push(`${fmtNum(S.total)} ${T('个结果')}`);
  if (S.selected) {
    let label = S.selected;
    if (S.detail && S.detail.name === S.selected) label = S.detail.localized || S.detail.description || S.detail.name;
    parts.push(T('已选：') + label);
  }
  el.textContent = parts.join(' · ');
  el.title = el.textContent;
}

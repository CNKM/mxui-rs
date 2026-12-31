/* state.js - shared application state.
   S  = server snapshot + cross-module data (polled config, folders, filters, selection)
   UI = the few layout / modal flags shared across modules.
   Module-private state (list caches, hero request sequence, progress modals, ...) lives in the
   module that owns it. */

export const ICON_MIN = 24, ICON_MAX = 96, ICON_DEFAULT = 32;

// fields where "larger / newer first" is the natural order; everything else sorts A→Z
export const SORT_DESC = new Set(['year', 'roms', 'chd', 'players', 'plays', 'rating', 'refresh']);

export const S = {
  info: null,          // last /api/state snapshot
  cfg: {},             // config part of the snapshot
  folders: [],         // rail tree from /api/folders
  favSet: new Set(),   // favourite machine names
  folder: 'all',
  q: '',
  filters: { mt: 15, rt: 3, ds: 7, ct: 3, me: 3, st: 3, chd: 3 },
  excluded: [],        // globally excluded rail node ids (config.json `excluded`)
  sort: 'desc',
  asc: true,
  view: 'list',        // 'list' | 'grid'
  total: null,         // result count of the current query (null while loading)
  selected: null,      // selected machine name
  detail: null,        // detail payload of the selected machine
  update: null,        // last /api/update payload
};

export const UI = {
  rowH: ICON_DEFAULT + 28, // list row height in px = icon size + 28 (kept in sync with --row-h by applyIconSize)
  iconSize: ICON_DEFAULT,  // live list icon size in px (what the settings page edits)
  modalLocked: false,      // true while a modal must stay open (ROM audit / names import in progress)
};

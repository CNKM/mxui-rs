/* hooks.js - tiny pub/sub that decouples the state poll (app.js) from feature modules.
   No imports, so every subscriber module can register at load time without touching app.js. */
const stateHooks = [];

// feature modules subscribe to every /api/state tick (boot overlay, progress modals, last-run tile)
export function onState(fn) { stateHooks.push(fn); }

export function emitState(st, prog) {
  for (const fn of stateHooks) { try { fn(st, prog); } catch { /* a broken subscriber must not stop the poll */ } }
}

/* bus.js - late-bound cross-module actions. Feature modules register their public actions here
   at load time and call each other through `bus`, which keeps the module graph acyclic:
   app / list / detail / hero no longer import each other in a loop. */
export const bus = {};

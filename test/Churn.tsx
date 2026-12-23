import "./Demo";
import { untracked } from "nsh";
import { actual, counting } from "../src/session";

let id = 10;
/** Thirty apps play one after the other, each on a stream of its own; then says how many are still counted. */
const timer = setInterval(() => {
  const now = untracked(actual)!;
  id += 1;
  actual.set({ ...now, apps: [{ id, name: `App ${id}`, volume: 0.5, mute: false }], error: id === 40 ? `counted ${[...counting.keys()].filter((key) => key.startsWith("app-")).length}` : null });
  if (id === 40) clearInterval(timer);
}, 40);

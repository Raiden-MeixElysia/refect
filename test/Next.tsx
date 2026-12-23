import "./Demo";
import { effect, untracked } from "nsh";
import { actual, refused } from "../src/session";

const now = untracked(actual)!;
/** Another edited preset opens once the first one could not be saved. */
effect(() => {
  if (Object.keys(refused()).length) queueMicrotask(() => actual.set({ ...now, preset: { ...now.preset, name: "Night Shift", opened: 4 } }));
});

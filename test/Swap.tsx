import "./Demo";
import { effect, untracked } from "nsh";
import { actual, editing } from "../src/session";

const now = untracked(actual)!;
/** Another preset opens as soon as a point is dragged. */
effect(() => {
  if (editing()) queueMicrotask(() => actual.set({ ...now, preset: { ...now.preset, opened: 4 } }));
});

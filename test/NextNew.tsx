import "./New";
import { effect, untracked } from "nsh";
import { actual, refused } from "../src/session";

const now = untracked(actual)!;
/** Another new preset is started once the first one could not be filled. */
effect(() => {
  if (Object.keys(refused()).length) queueMicrotask(() => actual.set({ ...now, preset: { ...now.preset, opened: now.preset.opened + 1 } }));
});

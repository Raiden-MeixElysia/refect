import "./Demo";
import { effect, untracked } from "nsh";
import { actual, previewed } from "../src/session";

const now = untracked(actual)!;
effect(() => {
  const error = previewed() ? "previewing" : null;
  // Another preset changes meanwhile.
  const library = now.library.map((preset) => (preset.name === "Desk Speakers" ? { ...preset, modified: error !== null } : preset));
  queueMicrotask(() => actual.set({ ...now, library, error }));
});

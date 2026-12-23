import "./Demo";
import { effect, untracked } from "nsh";
import { actual, previewed } from "../src/session";

const now = untracked(actual)!;
/** The previewed preset's file is written again with other bands. */
effect(() => {
  if (previewed()) queueMicrotask(() => actual.set({ ...now, library: now.library.map((preset) => (preset.name === "Desk Speakers" ? { ...preset, revision: "2" } : preset)) }));
});

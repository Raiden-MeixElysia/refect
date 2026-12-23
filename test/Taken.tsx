import "./Demo";
import { effect, untracked } from "nsh";
import { actual, status } from "../src/session";

const now = untracked(actual)!;
/** The session takes the change of the sidebar. */
effect(() => {
  if (!status()!.look.sidebar_pinned && untracked(actual)!.look.sidebar_pinned) queueMicrotask(() => actual.set({ ...now, look: { ...now.look, sidebar_pinned: false } }));
});

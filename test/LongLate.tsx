import "./Long";
import { effect, untracked } from "nsh";
import { actual, previewed } from "../src/session";

/** Says while a preset of the long list is previewed. */
effect(() => {
  const error = previewed() ? "previewing" : null;
  queueMicrotask(() => actual.set({ ...untracked(actual)!, error }));
});

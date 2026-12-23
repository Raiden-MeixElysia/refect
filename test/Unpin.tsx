import "./Demo";
import { untracked } from "nsh";
import { actual } from "../src/session";

const now = untracked(actual)!;
/** Something else than the window hides the sidebar after a second. */
setTimeout(() => actual.set({ ...now, error: "hidden", look: { ...now.look, sidebar_pinned: false } }), 1000);

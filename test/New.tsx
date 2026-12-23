import "./Demo";
import { untracked } from "nsh";
import { actual } from "../src/session";

const now = untracked(actual)!;
actual.set({ ...now, creating: true, library: now.library.map((preset) => ({ ...preset, active: false })), preset: { ...now.preset, name: "Flat", current: null, modified: false } });

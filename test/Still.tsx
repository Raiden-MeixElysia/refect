import "./Demo";
import { untracked } from "nsh";
import { actual } from "../src/session";

const now = untracked(actual)!;
actual.set({ ...now, look: { ...now.look, sidebar_animation: false } });

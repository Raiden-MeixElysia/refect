import "./Demo";
import { untracked } from "nsh";
import { actual } from "../src/session";

const now = untracked(actual)!;
actual.set({ ...now, apps: now.apps.map((app) => ({ ...app, mute: true })) });

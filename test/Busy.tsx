import "./Demo";
import { untracked } from "nsh";
import { actual } from "../src/session";

setInterval(() => {
  const now = untracked(actual)!;
  actual.set({ ...now, apps: now.apps.map((app) => ({ ...app, volume: (app.volume + 0.01) % 1 })), outputs: now.outputs.map((output) => ({ ...output })), preset_list: { ...now.preset_list, counts: [...now.preset_list.counts] } });
}, 50);

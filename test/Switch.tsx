import "./Demo";
import { untracked } from "nsh";
import { actual } from "../src/session";

const now = untracked(actual)!;
/** Another preset opens after a second, with every point far from where it was. */
setTimeout(() => actual.set({ ...now, error: "switched", preset: { ...now.preset, opened: 4, bands: now.preset.bands.map((band) => ({ ...band, freq: 18000, gain: 22 })) } }), 1000);

import "../Main";
import { actual } from "../src/session";

const FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
const GAINS = [6, 4.5, 2, -1.5, -3, -1, 1.5, 3.5, 5, 2.5];

actual.set({
  engine: "running",
  error: null,
  bypass: false,
  preset: { name: "Late Night", preamp: -6, bands: FREQS.map((freq, i) => ({ index: i + 1, freq, gain: GAINS[i], q: 1.1, kind_key: "bell" })) },
  outputs: [{ name: "a", label: "Studio Monitors", selected: true }, { name: "b", label: "Headphones", selected: false }],
  apps: [{ id: 1, name: "Music", volume: 0.8, mute: false }, { id: 2, name: "Browser", volume: 0.45, mute: false }],
});

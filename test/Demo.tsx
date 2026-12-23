import "../Main";
import { actual } from "../src/session";

const FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
const GAINS = [6, 4.5, 2, -1.5, -3, -1, 1.5, 3.5, 5, 2.5];

actual.set({
  engine: "running",
  error: null,
  bypass: false,
  creating: false,
  library: [
    { index: 40, name: "Late Night", group_key: "saved", active: true, modified: true, file: "late-night.json", catalog_id: null },
    { index: 41, name: "Desk Speakers", group_key: "saved", active: false, modified: false, file: "desk-speakers.json", catalog_id: null },
    { index: 3, name: "Sennheiser HD 600", group_key: "autoeq", active: false, modified: false, file: null, catalog_id: null },
    { index: 7, name: "Sony WH-1000XM4", group_key: "autoeq", active: false, modified: true, file: null, catalog_id: null },
  ],
  preset: { name: "Late Night", opened: 3, current: 40, modified: true, preamp: -6, bands: FREQS.map((freq, i) => ({ index: i + 1, freq, gain: GAINS[i], q: 1.1, kind_key: "bell" })) },
  outputs: [{ name: "a", label: "Studio Monitors", selected: true }, { name: "b", label: "Headphones", selected: false }],
  apps: [{ id: 1, name: "Music", volume: 0.8, mute: false }, { id: 2, name: "Browser", volume: 0.45, mute: false }],
});

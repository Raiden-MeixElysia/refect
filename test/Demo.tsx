import "../Main";
import { actual } from "../src/session";

const LIGHT = { page: "#ffffffff", panel: "#fff8f8f8", panel_hi: "#ffefefef", border: "#24171717", text: "#ff171717", faint: "#ff828282", accent: "#ff006ae6", ink: "#fffcfdff", ok: "#ff0b751b", err: "#ffc4252b" };

const FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
const GAINS = [6, 4.5, 2, -1.5, -3, -1, 1.5, 3.5, 5, 2.5];

actual.set({
  engine: "running",
  error: null,
  bypass: false,
  creating: false,
  library: [
    { index: 40, name: "Late Night", group_key: "saved", active: true, modified: true, file: "late-night.json", catalog_id: null, revision: "0", preamp: -6 },
    { index: 41, name: "Desk Speakers", group_key: "saved", active: false, modified: false, file: "desk-speakers.json", catalog_id: null, revision: "1", preamp: -2.5 },
    { index: 3, name: "Sennheiser HD 600", group_key: "autoeq", active: false, modified: false, file: null, catalog_id: null, revision: "0", preamp: -6.1 },
    { index: 7, name: "Sony WH-1000XM4", group_key: "autoeq", active: false, modified: true, file: null, catalog_id: null, revision: "0", preamp: -4.3 },
  ],
  preset: { name: "Late Night", opened: 3, current: 40, modified: true, preamp: -6, bands: FREQS.map((freq, i) => ({ index: i + 1, freq, gain: GAINS[i], q: 1.1, kind_key: "bell" })) },
  preset_list: { filter: "all", sort: "library", compact: true, shown: [40, 41, 3, 7], counts: [4, 2, 2, 2] },
  auto_output: true,
  auto_preamp: false,
  autoload: { a: "Late Night", b: "Desk Speakers" },
  linked: true,
  output: "a",
  output_label: "Studio Monitors",
  look: { theme: "light", theme_pack: "vercel", accent: "amber", font: "sans", text_size: "default", user_scale: 1, corner: "default", show_grid: true, show_preamp: true, fill_curve: true, show_spectrum: true, viz: "bars", sidebar_animation: true, sidebar_pinned: true },
  appearance: { dark: false, theme: "light", theme_pack: "vercel", theme_pack_name: "Vercel", font: "sans", text_scale: 1, user_scale: 1, colors: LIGHT },
  outputs: [{ name: "a", label: "Studio Monitors", selected: true }, { name: "b", label: "Headphones", selected: false }],
  apps: [{ id: 1, name: "Music", volume: 0.8, mute: false }, { id: 2, name: "Browser", volume: 0.45, mute: false }],
});

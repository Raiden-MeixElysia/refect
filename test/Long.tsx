import "./Demo";
import { untracked } from "nsh";
import { actual } from "../src/session";

const now = untracked(actual)!;
const library = Array.from({ length: 80 }, (_, i) => ({ ...now.library[1], index: 100 + i, name: `Preset ${i}`, file: `${i}.json` }));
actual.set({ ...now, library, preset_list: { ...now.preset_list, shown: library.map((preset) => preset.index) } });

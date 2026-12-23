import "./Demo";
import { actual } from "../src/session";

const DARK = { page: "#ff000000", panel: "#ff0f0f0f", panel_hi: "#ff1f1f1f", border: "#1aededed", text: "#ffededed", faint: "#ff7d7d7d", accent: "#ff52a8ff", ink: "#ff000000", ok: "#ff62c073", err: "#ffff6166" };

const light = actual()!;
actual.set({ ...light, look: { ...light.look, theme: "dark" }, appearance: { ...light.appearance, dark: true, theme: "dark", colors: DARK } });

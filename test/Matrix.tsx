import "./Demo";
import { actual } from "../src/session";

const MATRIX = { page: "#ff080b08", panel: "#ff171b17", panel_hi: "#ff212621", border: "#1ab3ecbf", text: "#ffb3ecbf", faint: "#ff7d9282", accent: "#ff5fe387", ink: "#ff040504", ok: "#ff00b356", err: "#fff85552" };

const light = actual()!;
actual.set({ ...light, look: { ...light.look, theme: "dark", theme_pack: "matrix" }, appearance: { ...light.appearance, dark: true, theme: "dark", theme_pack: "matrix", theme_pack_name: "Matrix", colors: MATRIX } });

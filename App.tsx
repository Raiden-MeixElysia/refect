import "./Main";
import { colorScheme, effect, reduceMotion } from "nsh";
import { Application } from "nsh/desktop";
import { Session } from "refect-native";
import { start } from "./src/session";
import { stayInTray } from "./src/tray";
import { check } from "./src/updates";

Application.on("quit", () => Session.stop());
if (start(colorScheme() === "dark", reduceMotion())) {
  stayInTray();
  effect(() => Session.surroundings(colorScheme() === "dark", reduceMotion()));
  void check();
} else {
  console.warn("refect: already running");
  Application.quit();
}

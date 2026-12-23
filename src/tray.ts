import { computed, effect } from "nsh";
import { Application, Tray } from "nsh/desktop";
import icon from "../assets/refect-tray.svg";
import updateIcon from "../assets/refect-tray-update.svg";
import { copy } from "./copy";
import { setBypass, status } from "./session";
import { update } from "./updates";
import { openAbout, openWindow } from "./window";

/** The longest tooltip Windows shows, in UTF-16 units. */
const TIP = 127;

/** The tooltip, whose preset name gives way to what follows it. */
export function tooltip(name: string | undefined, bypass: boolean, version: string | undefined) {
  const tip = (shown: string) => {
    const now = name === undefined ? "Refect" : bypass ? copy.trayTipBypassed(shown) : copy.trayTip(shown);
    return version === undefined ? now : copy.trayTipUpdate(now, version);
  };
  // One unit more than fits tells that the name was longer.
  const letters = [...(name ?? "").slice(0, TIP + 1)];
  if (tip(letters.join("")).length <= TIP) return tip(letters.join(""));
  while (letters.length && tip(`${letters.join("")}…`).length > TIP) letters.pop();
  return tip(`${letters.join("")}…`);
}

/** Keeps Refect running behind its tray icon while the window is closed. */
export function stayInTray() {
  Application.setQuitMode("explicit");
  Application.on("reopen", openWindow);
  const bypass = computed(() => status()?.bypass ?? false);
  const preset = computed(() => status()?.preset.name);
  effect(() => {
    const name = preset();
    const found = update();
    Tray.set({
      icon: found ? updateIcon : icon,
      tooltip: tooltip(name, bypass(), found?.version),
      onClick: openWindow,
      menu: [
        { label: copy.trayOpen, onSelect: openWindow },
        name !== undefined && { label: copy.trayBypass, checked: bypass(), onSelect: () => setBypass(!bypass()) },
        found && { label: copy.trayUpdate(found.version), onSelect: openAbout },
        { type: "separator" },
        { label: copy.trayQuit, onSelect: () => Application.quit() },
      ],
    });
  });
}

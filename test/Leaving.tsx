import "./Demo";
import { effect, untracked } from "nsh";
import { actual, appKey, setApp, settled } from "../src/session";

const now = untracked(actual)!;
const [music, browser] = now.apps;
/** Once a volume is dragged another app is refused a change, then stops, and a third starts to play above. */
effect(() => {
  if (settled(appKey(music.id))) return;
  queueMicrotask(() => {
    if (untracked(actual)!.apps !== now.apps) return;
    setApp(browser.id, { mute: true });
    actual.set({ ...now, apps: [{ id: 3, name: "Radio", volume: 0.3, mute: false }, music] });
  });
});

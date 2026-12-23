import { signal, untracked } from "nsh";
import { Window } from "nsh/desktop";
import type { Listed } from "./session";

/** Whether the window is open; the equalizer works on without it. */
export const shown = signal(true);
type Page = "equalizer" | "library" | "settings";
export const page = signal<Page>("equalizer");
/** Whether a narrow window shows its presets. */
export const drawer = signal(false);
/** The preset whose deletion is to be confirmed. */
export const deleting = signal<Listed | null>(null);

/** Whether the settings are to show their About section next. */
export const aboutAsked = signal(false);

/** Shows `next` with nothing over it. */
export function show(next: Page) {
  drawer.set(false);
  deleting.set(null);
  page.set(next);
}

/** Opens the window, or brings it to the front. */
export function openWindow() {
  shown.set(true);
  untracked(() => Window.get("main"))?.focus();
}

/** Opens the window where updates are installed. */
export function openAbout() {
  aboutAsked.set(true);
  show("settings");
  openWindow();
}

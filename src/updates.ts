import { openUrl, signal, untracked } from "nsh";
import { checkForUpdate, downloadUpdate, installAndRestart, installOnQuit } from "nsh/updater";
import type { AppUpdate } from "nsh/updater";
import { copy } from "./copy";
import { message } from "./session";

const RELEASES = "https://github.com/wixisse/refect/releases/tag/v";

type Step = "idle" | "checking" | "current" | "available" | "installing" | "ready";

/** How far the update has come. */
export const step = signal<Step>("idle");
/** The newer version, once a check found one. */
export const update = signal<AppUpdate | null>(null);
/** Why the last step failed. */
export const updateError = signal("");

const busy = () => ["checking", "installing", "ready"].includes(untracked(step));

/** Asks GitHub for a newer release. */
export async function check() {
  if (busy()) return;
  step.set("checking");
  updateError.set("");
  try {
    update.set(await checkForUpdate());
    step.set(untracked(update) ? "available" : "current");
  } catch (error) {
    console.error(`refect: update check: ${message(error)}`);
    updateError.set(copy.updateCheckFailed(message(error)));
    step.set(untracked(update) ? "available" : "idle");
  }
}

async function install(work: () => Promise<void>, from: Step, failed: (cause: string) => string) {
  updateError.set("");
  try {
    await work();
  } catch (error) {
    console.error(`refect: update install: ${message(error)}`);
    updateError.set(failed(message(error)));
    step.set(from);
  }
}

/** Downloads the update and checks it against the release; it is in place after the next quit. */
export function download() {
  if (busy()) return;
  step.set("installing");
  return install(async () => {
    await downloadUpdate();
    await installOnQuit();
    step.set("ready");
  }, "available", copy.updateInstallFailed);
}

/** Puts the downloaded update in place and starts it. */
export function restart() {
  if (untracked(step) !== "ready") return;
  step.set("installing");
  return install(installAndRestart, "ready", copy.updateRestartFailed);
}

/** Shows the release in the browser, where Refect cannot replace itself. */
export async function openRelease() {
  const url = RELEASES + untracked(update)!.version;
  updateError.set("");
  try {
    const { opened } = await openUrl(url);
    if (!opened) throw new Error(url);
  } catch (error) {
    updateError.set(copy.updateOpenFailed(message(error)));
  }
}

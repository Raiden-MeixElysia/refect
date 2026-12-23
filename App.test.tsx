import { expect, open, test } from "nsh/test";
import type { MouseEvent, ViewRef } from "nsh";
import { headsFor, safeTriangle } from "./src/menu";
import { tooltip } from "./src/tray";

test("the window waits for the session", async () => {
  const app = await open("./Main.tsx", { width: 1120, height: 740 });
  await app.waitFor("Starting");
  expect(app.shows("Starting")).toBe(true);
});

test("the equalizer shows the preset, the output and the apps", async () => {
  const app = await open("./test/Demo.tsx", { width: 1120, height: 740 });
  await app.waitFor("Late Night");
  for (const text of ["Studio Monitors", "Music", "Browser", "16k"]) expect(app.shows(text)).toBe(true);
});

test("dragging a point on the curve moves its band and says when nothing answers", async () => {
  const app = await open("./test/Demo.tsx", { width: 780, height: 740 });
  await app.waitFor("Late Night");
  expect(app.shows("32 Hz")).toBe(true);
  await app.drag("id:curve", { x: 0, y: -60 });
  expect(app.shows("32 Hz")).toBe(false);
  await app.waitFor("the session has not started");
});

const answering = (ask: (command: string) => void) => ({
  "refect-native": {
    "Session.ask": async (command: string) => {
      ask(command);
      return JSON.stringify({ ok: false, error: "refused" });
    },
  },
});

test("a refused mute and a refused output leave the controls at the real values", async () => {
  const app = await open("./test/Demo.tsx", { width: 1120, height: 740, modules: answering(() => {}) });
  await app.waitFor("080");
  await app.press("label:Mute Music");
  await app.waitFor("refused");
  await app.waitFor("080");
  await app.press("label:Output");
  await app.press("Headphones");
  await app.waitFor("Studio Monitors");
  expect(app.shows("Headphones")).toBe(false);
});

test("an app that is muted already is unmuted by its first press", async () => {
  const sent: string[] = [];
  const app = await open("./test/Muted.tsx", { width: 1120, height: 740, modules: answering((command) => sent.push(command)) });
  await app.press("label:Unmute Music");
  await app.waitFor("refused");
  expect(JSON.parse(sent[0]).mute).toBe(false);
});

test("a session that cannot start says why", async () => {
  const app = await open("./test/Failed.tsx", { width: 1120, height: 740 });
  await app.waitFor("no folder");
  expect(app.shows("Starting")).toBe(false);
});

/** Answers like a session whose app takes every change, after a while. */
function obeying(sent: { cmd: string; mute?: boolean; volume?: number }[]) {
  const app = { id: 1, name: "Music", volume: 0.8, mute: true };
  return {
    "refect-native": {
      "Session.ask": async (line: string) => {
        const command = JSON.parse(line);
        sent.push(command);
        await new Promise((done) => setTimeout(done, 40));
        if (command.cmd === "app-mute") app.mute = command.mute;
        if (command.cmd === "app-volume") app.volume = command.volume;
        return JSON.stringify({ ok: true, data: { apps: [app], outputs: [] } });
      },
    },
  };
}

test("dragging a muted app's volume sets the volume before the app is heard", async () => {
  const sent: { cmd: string; mute?: boolean }[] = [];
  const app = await open("./test/Muted.tsx", { width: 1120, height: 740, modules: obeying(sent) });
  await app.drag("label:Volume for Music", { x: 30, y: 0 });
  await new Promise((done) => setTimeout(done, 500));
  const unmuted = sent.findIndex((command) => command.cmd === "app-mute");
  expect(sent[0].cmd).toBe("app-volume");
  expect(unmuted > 0 && sent[unmuted].mute === false).toBe(true);
});

test("a volume the system did not take springs back", async () => {
  const app = await open("./test/Demo.tsx", {
    width: 1120,
    height: 740,
    modules: { "refect-native": { "Session.ask": async () => JSON.stringify({ ok: true, data: { apps: [{ id: 1, name: "Music", volume: 0.8, mute: false }], outputs: [] } }) } },
  });
  await app.waitFor("080");
  await app.drag("label:Volume for Music", { x: -30, y: 0 });
  await app.waitFor("The system did not apply the volume or mute change for Music.");
  await app.waitFor("080");
});

test("an app whose volume was not taken, even by a little, or that is gone stays muted", async () => {
  for (const short of [0.009, null]) {
    const sent: { cmd: string }[] = [];
    const ask = async (line: string) => {
      const command = JSON.parse(line);
      sent.push(command);
      return JSON.stringify({ ok: true, data: { apps: short === null ? [] : [{ id: 1, name: "Music", volume: command.volume + short, mute: true }], outputs: [] } });
    };
    const app = await open("./test/Muted.tsx", { width: 1120, height: 740, modules: { "refect-native": { "Session.ask": ask } } });
    await app.drag("label:Volume for Music", { x: 30, y: 0 });
    await app.waitFor("The system did not apply the volume or mute change for Music.");
    expect(sent.length > 0 && sent.every((command) => command.cmd === "app-volume")).toBe(true);
  }
});

test("an output the system did not switch to is named, also after another was chosen first", async () => {
  const ask = async (line: string) => {
    const { name } = JSON.parse(line);
    await new Promise((done) => setTimeout(done, 1500));
    return JSON.stringify({ ok: true, data: { apps: [], outputs: [{ name: "a", label: "Studio Monitors", selected: false }, { name: "b", label: "Headphones", selected: name === "b" }] } });
  };
  const app = await open("./test/Demo.tsx", { ...wide, modules: { "refect-native": { "Session.ask": ask } } });
  await app.press("label:Output");
  await app.press("Headphones");
  await app.press("label:Output");
  await app.press("Studio Monitors");
  await app.waitFor("The system did not switch audio output to Studio Monitors.");
  expect(app.shows("The system did not switch audio output to Headphones.")).toBe(false);
});

test("a volume dragged while other apps come, go and fail follows the pointer to the end", async () => {
  for (const size of [{ width: 1120, height: 740 }, { width: 560, height: 1600 }]) {
    const last: number[] = [];
    for (const entry of ["./test/Demo.tsx", "./test/Leaving.tsx"]) {
      const sent: Command[] = [];
      const ask = async (line: string) => {
        const command = JSON.parse(line);
        sent.push(command);
        return JSON.stringify(command.id === 2 ? { ok: false, error: "refused" } : { ok: true, data: { apps: [{ id: 1, name: "Music", volume: command.volume, mute: false }], outputs: [] } });
      };
      const app = await open(entry, { ...size, modules: { "refect-native": { "Session.ask": ask } } });
      await app.drag("label:Volume for Music", { x: -60, y: 0 });
      await app.wait(300);
      expect(app.shows("Radio")).toBe(entry === "./test/Leaving.tsx");
      last.push(sent.filter((command) => command.id === 1).at(-1)!.volume as number);
    }
    expect(last[1]).toBe(last[0]);
  }
});

test("apps that stopped are no longer counted", async () => {
  const app = await open("./test/Churn.tsx", { width: 1120, height: 740 });
  await app.waitFor("App 40", { timeout: 4000 });
  expect(["counted 0", "counted 1", "counted 2"].some((text) => app.shows(text))).toBe(true);
});

test("a status that cannot be read does not stop the next preset command", async () => {
  const sent: Command[] = [];
  const modules = presets(sent);
  const app = await open("./test/Demo.tsx", { ...wide, modules: { "refect-native": { ...modules["refect-native"], "Session.version": 7, "Session.status": "broken", "Session.rate": 48000 } } });
  await app.press("SAVE CHANGES");
  await app.waitUntil(() => sent.length === 1);
  await app.wait(300);
  await app.press("REVERT");
  await app.waitUntil(() => sent.length === 2);
  expect(sent.map((command) => command.cmd)).toEqual(["save", "revert"]);
});

test("dragging a point only upwards leaves its frequency alone", async () => {
  const sent: string[] = [];
  const app = await open("./test/Demo.tsx", { width: 780, height: 740, modules: answering((command) => sent.push(command)) });
  await app.drag("id:curve", { x: 0, y: -60 });
  await app.waitFor("refused");
  expect(sent.length > 0 && sent.every((command) => !("freq" in JSON.parse(command)))).toBe(true);
});

type Command = { cmd: string; [field: string]: unknown };

const PROFILES = ["Acme One · AutoEQ", "Bravo Two · oratory1990"].map((name, i) => ({ id: `p${i}`, name, creator: "", details: "" }));

/** Answers preset commands after a while and records them; the catalog holds two profiles. */
function presets(sent: Command[], load: () => string = () => "") {
  const answer = JSON.stringify({ ok: true, data: { apps: [], outputs: [], preset: { name: "Warm Room" } } });
  return {
    "refect-native": {
      "Session.ask": async (line: string) => {
        await new Promise((done) => setTimeout(done, 40));
        const command = JSON.parse(line);
        if (command.cmd === "preview") return JSON.stringify({ ok: true, data: { bands: [] } });
        sent.push(command);
        return answer;
      },
      "Catalog.load": async () => load(),
      "Catalog.bundled": ["AKG K371", "Sennheiser HD 600"],
      "Catalog.search": JSON.stringify({ total: 240, profiles: PROFILES }),
      "Catalog.install": async (id: string) => {
        sent.push({ cmd: "download", id });
        return answer;
      },
    },
  };
}

const wide = { width: 1360, height: 820, platform: "windows" } as const;

test("the sidebar finds a preset and opens it after the edits made before", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets(sent) });
  await app.waitFor("Sennheiser HD 600");
  await app.type("label:Search presets", "desk");
  await app.waitFor("Desk Speakers");
  expect(app.shows("Sennheiser HD 600")).toBe(false);
  await app.drag("label:Preamp", { x: 0, y: -20 });
  await app.press("Desk Speakers");
  await new Promise((done) => setTimeout(done, 400));
  expect(sent.map((command) => command.cmd)).toEqual(["preamp", "select"]);
  expect(sent[1].file).toBe("desk-speakers.json");
});

test("a press on the magnifying glass lets the user type, and Escape empties the search", async () => {
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets([]) });
  await app.waitFor("Sennheiser HD 600");
  await app.press("id:search", { position: { x: 16, y: 16 } });
  for (const key of ["d", "e", "s", "k"]) await app.keyboard.press(key);
  await app.waitFor("Desk Speakers");
  expect(app.shows("Sennheiser HD 600")).toBe(false);
  await app.keyboard.press("escape");
  await app.waitFor("Sennheiser HD 600");
  await app.keyboard.press("d");
  await app.press("label:Clear search");
  await app.keyboard.press("h");
  await app.keyboard.press("d");
  await app.waitFor("Sennheiser HD 600");
  expect(app.shows("Desk Speakers")).toBe(false);
});

test("a saved preset is deleted only once confirmed", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets(sent) });
  await app.hover("Desk Speakers");
  await app.press("label:Delete Desk Speakers");
  await app.waitFor("This deletes the preset file permanently and cannot be undone.");
  expect(sent.length).toBe(0);
  await app.press("CANCEL");
  await new Promise((done) => setTimeout(done, 200));
  expect(sent.length).toBe(0);
});

test("the library lists bundled and community presets, searches and downloads one", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets(sent) });
  await app.press("LIBRARY");
  await app.waitFor("Bravo Two · oratory1990");
  for (const text of ["AKG K371", "2 installed", "SHOW 100 MORE"]) expect(app.shows(text)).toBe(true);
  await app.type("label:Search library", "bravo");
  await app.waitFor("Bravo Two · oratory1990");
  expect(app.shows("AKG K371")).toBe(false);
  await app.press("label:Install Bravo Two · oratory1990");
  await new Promise((done) => setTimeout(done, 200));
  expect(sent.some((command) => command.cmd === "download" && command.id === "p1")).toBe(true);
});

test("a catalog that cannot load says why and offers another try", async () => {
  const load = () => {
    throw new Error("no network");
  };
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets([], load) });
  await app.press("LIBRARY");
  await app.waitFor("no network");
  await app.waitFor("RETRY");
  expect(app.shows("AKG K371")).toBe(true);
});

test("a new preset is imported from a file, named and saved", async () => {
  const sent: Command[] = [];
  const app = await open("./test/New.tsx", { ...wide, modules: presets(sent) });
  await app.waitFor("IMPORT FILE");
  app.onPick(() => [{ name: "warm.json", data: new TextEncoder().encode("{}") }]);
  await app.press("IMPORT FILE");
  await new Promise((done) => setTimeout(done, 200));
  await app.type("label:Preset name", "Warm");
  await app.press("SAVE");
  await new Promise((done) => setTimeout(done, 200));
  expect(sent.map((command) => command.cmd)).toEqual(["import", "save"]);
  expect(sent[0].text).toBe("{}");
});

test("an imported preset brings its own name even when the status cannot be read", async () => {
  const sent: Command[] = [];
  const modules = presets(sent);
  const app = await open("./test/New.tsx", { ...wide, modules: { "refect-native": { ...modules["refect-native"], "Session.version": 7, "Session.status": "broken", "Session.rate": 48000 } } });
  await app.waitFor("IMPORT FILE");
  app.onPick(() => [{ name: "warm.json", data: new TextEncoder().encode("{}") }]);
  await app.press("IMPORT FILE");
  await app.waitUntil(() => sent.length === 1);
  await app.wait(300);
  await app.press("SAVE");
  await app.waitUntil(() => sent.length === 2);
  expect(sent[1]).toEqual({ cmd: "save", name: "Warm Room", opened: 3 });
});

test("the sidebar finds a group by its name and reverts a preset that is not open", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets(sent) });
  await app.type("label:Search presets", "autoeq");
  await app.waitFor("Sony WH-1000XM4");
  expect(app.shows("Desk Speakers")).toBe(false);
  await app.press("label:Revert Sony WH-1000XM4");
  await new Promise((done) => setTimeout(done, 200));
  expect(sent).toEqual([{ cmd: "revert", name: "Sony WH-1000XM4", file: null, catalog_id: null }]);
});

test("a new preset starts simple and keeps its name through the library", async () => {
  const sent: Command[] = [];
  const app = await open("./test/New.tsx", { ...wide, modules: presets(sent) });
  await app.waitFor("PRESET NAME");
  expect(app.shows("16k")).toBe(false);
  await app.press("ADVANCED");
  await app.waitFor("16k");
  await app.type("label:Preset name", "Warm");
  await app.press("LIBRARY");
  await app.waitFor("AKG K371");
  await app.press("NEW PRESET");
  await app.waitFor("PRESET NAME");
  await app.press("SAVE");
  await new Promise((done) => setTimeout(done, 200));
  expect(sent).toEqual([{ cmd: "save", name: "Warm", opened: 3 }]);
});

test("a file that is not text is refused", async () => {
  const sent: Command[] = [];
  const app = await open("./test/New.tsx", { ...wide, modules: presets(sent) });
  app.onPick(() => [{ name: "warm.json", data: new Uint8Array([0x7b, 0xff, 0x7d]) }]);
  await app.press("IMPORT FILE");
  await app.waitFor("Could not import warm.json: file is not valid UTF-8 text.");
  expect(sent.length).toBe(0);
});

test("a failed import stays on screen while another new preset is imported", async () => {
  const app = await open("./test/NextNew.tsx", { ...wide, modules: presets([]) });
  app.onPick(() => [{ name: "warm.json", data: new Uint8Array([0x7b, 0xff, 0x7d]) }]);
  await app.press("IMPORT FILE");
  await app.waitFor("Could not import warm.json: file is not valid UTF-8 text.");
  app.onPick(() => [{ name: "cold.json", data: new TextEncoder().encode("{}") }]);
  await app.press("IMPORT FILE");
  await app.wait(300);
  expect(app.shows("Could not import warm.json: file is not valid UTF-8 text.")).toBe(true);
});

test("a community preset is removed only once confirmed", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Community.tsx", { ...wide, modules: presets(sent) });
  await app.press("LIBRARY");
  await app.waitFor("Bravo Two · oratory1990");
  expect(app.shows("label:Install Acme One · AutoEQ")).toBe(true);
  await app.press("label:Remove Bravo Two · oratory1990");
  await app.waitFor("This deletes the preset file permanently and cannot be undone.");
  expect(sent.length).toBe(0);
  await app.press("DELETE");
  await new Promise((done) => setTimeout(done, 200));
  expect(sent).toEqual([{ cmd: "delete", name: "Bravo Two · oratory1990", file: "bravo.json", catalog_id: "p1" }]);
});

test("one failed install stays on screen when another succeeds", async () => {
  const modules = presets([]);
  const install = modules["refect-native"]["Catalog.install"];
  modules["refect-native"]["Catalog.install"] = async (id: string) => {
    if (id === "p0") throw new Error("no profile");
    await new Promise((done) => setTimeout(done, 100));
    return install(id);
  };
  const app = await open("./test/Demo.tsx", { ...wide, modules });
  await app.press("LIBRARY");
  await app.press("label:Install Acme One · AutoEQ");
  await app.press("label:Install Bravo Two · oratory1990");
  await new Promise((done) => setTimeout(done, 400));
  expect(app.shows("no profile")).toBe(true);
});

test("community presets are downloaded one at a time, in the order asked for", async () => {
  const steps: string[] = [];
  const modules = presets([]);
  modules["refect-native"]["Catalog.install"] = async (id: string) => {
    steps.push(`start ${id}`);
    await new Promise((done) => setTimeout(done, id === "p0" ? 200 : 20));
    steps.push(`end ${id}`);
    return "";
  };
  const app = await open("./test/Demo.tsx", { ...wide, modules });
  await app.press("LIBRARY");
  await app.press("label:Install Acme One · AutoEQ");
  await app.press("label:Install Bravo Two · oratory1990");
  await app.waitUntil(() => steps.length === 4);
  expect(steps).toEqual(["start p0", "end p0", "start p1", "end p1"]);
});

test("a preset's failed save stays on screen while another preset is saved", async () => {
  const ask = async (line: string) => JSON.stringify(JSON.parse(line).opened === 3 ? { ok: false, error: "disk full" } : { ok: true, data: { apps: [], outputs: [] } });
  const app = await open("./test/Next.tsx", { ...wide, modules: { "refect-native": { "Session.ask": ask } } });
  await app.press("SAVE CHANGES");
  await app.waitFor("disk full");
  await app.waitFor("Night Shift");
  await app.press("SAVE CHANGES");
  await app.wait(300);
  expect(app.shows("disk full")).toBe(true);
});

test("the guard turned on wins over a preamp still on its way", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Guard.tsx", { width: 1120, height: 740, modules: presets(sent) });
  await app.waitFor("done");
  await app.wait(300);
  expect(sent).toEqual([{ cmd: "preamp", db: -1, opened: 3 }, { cmd: "auto-preamp", on: true }]);
});

test("the title's keys name the preset they were pressed for", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets(sent) });
  await app.press("REVERT");
  await app.press("SAVE CHANGES");
  await new Promise((done) => setTimeout(done, 300));
  expect(sent.map(({ cmd, opened }) => [cmd, opened])).toEqual([["revert", 3], ["save", 3]]);
});

test("a theme is found by name and chosen", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets(sent) });
  await app.press("SETTINGS");
  await app.waitFor("label:Vercel");
  await app.type("label:Search themes", "drac");
  await app.waitFor("label:Dracula");
  expect(app.shows("label:Vercel")).toBe(false);
  await app.press("label:Dracula");
  await new Promise((done) => setTimeout(done, 200));
  expect(sent).toEqual([{ cmd: "settings", set: { theme_pack: "dracula" } }]);
});

test("a refused setting leaves its switch at the real value", async () => {
  const sent: string[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: answering((command) => sent.push(command)) });
  await app.press("SETTINGS");
  await app.press("label:Grid");
  await app.waitFor("refused");
  await app.press("label:Grid");
  await new Promise((done) => setTimeout(done, 200));
  expect(sent.map((command) => JSON.parse(command).set)).toEqual([{ show_grid: false }, { show_grid: false }]);
});

test("a theme chosen after a reset wins over it", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets(sent) });
  await app.press("SETTINGS");
  await app.press("label:Dracula");
  await app.press("RESET TO DEFAULTS");
  await app.press("label:Nord");
  await new Promise((done) => setTimeout(done, 400));
  expect(sent.every((command) => command.cmd === "settings")).toBe(true);
  expect((sent[sent.length - 1].set as Record<string, unknown>).theme_pack).toBe("nord");
});

test("one refused link leaves another output's link to be removed", async () => {
  const sent: Command[] = [];
  const modules = {
    "refect-native": {
      "Session.ask": async (line: string) => {
        const command = JSON.parse(line);
        sent.push(command);
        await new Promise((done) => setTimeout(done, 300));
        return JSON.stringify(command.open ? { ok: false, error: "refused" } : { ok: true, data: { apps: [], outputs: [] } });
      },
    },
  };
  const app = await open("./test/Unlinked.tsx", { ...wide, modules });
  await app.press("SETTINGS");
  await app.press("label:Auto-load this preset for Studio Monitors");
  await app.press("label:Remove link for Headphones");
  await app.waitFor("refused");
  await new Promise((done) => setTimeout(done, 400));
  expect(sent).toEqual([{ cmd: "autoload", output: "a", open: true, opened: 3 }, { cmd: "autoload", output: "b", off: true }]);
});

test("clearing every link sends one command for each output", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets(sent) });
  await app.press("SETTINGS");
  await app.press("CLEAR ALL");
  await new Promise((done) => setTimeout(done, 400));
  expect(sent).toEqual([{ cmd: "autoload", off: true, output: "a" }, { cmd: "autoload", off: true, output: "b" }]);
});

test("an output's link is removed from the list", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets(sent) });
  await app.press("SETTINGS");
  await app.press("label:Remove link for Headphones");
  await new Promise((done) => setTimeout(done, 200));
  expect(sent).toEqual([{ cmd: "autoload", off: true, output: "b" }]);
});

test("the safe triangle runs from the pointer to the ends of the submenu's nearer edge", () => {
  const right = { x: 200, y: 0, width: 100, height: 160 };
  const from = { x: 20, y: 20 };
  expect(headsFor(from, { x: 110, y: 60 }, right)).toBe(true);
  expect(headsFor(from, { x: 40, y: 70 }, right)).toBe(false);
  expect(headsFor(from, { x: 10, y: 20 }, right)).toBe(false);
  expect(headsFor({ x: 380, y: 20 }, { x: 340, y: 40 }, right)).toBe(true);
});

/** A menu whose first submenu is open right of the pointer at (20, 38), and the pointer's moves. */
async function besideSubmenu() {
  const aim = safeTriangle();
  const to = (x: number, y: number) => aim.move({ pagePosition: { x, y } } as MouseEvent);
  await aim.place("show", { measure: async () => ({ pagePosition: { x: 200, y: 0 }, bounds: { size: { width: 100, height: 160 } } }) } as unknown as ViewRef);
  to(20, 36);
  to(20, 38);
  aim.ask("show", true, "hover");
  return { aim, to };
}

test("a short move toward a submenu holds the item it crosses until the pointer rests", async () => {
  const { aim, to } = await besideSubmenu();
  to(24, 40);
  aim.ask("sort", true, "hover");
  expect(aim.open()).toBe("show");
  await new Promise((done) => setTimeout(done, 400));
  expect(aim.open()).toBe("sort");
});

test("a short move out of the safe triangle opens the item under the pointer at once", async () => {
  const { aim, to } = await besideSubmenu();
  to(24.5, 40);
  aim.ask("sort", true, "hover");
  expect(aim.open()).toBe("show");
  to(21, 41);
  expect(aim.open()).toBe("sort");
});

test("a tremble on the way to a submenu does not switch", async () => {
  const { aim, to } = await besideSubmenu();
  to(40, 44);
  aim.ask("sort", true, "hover");
  to(40, 45);
  to(39, 45);
  expect(aim.open()).toBe("show");
});

test("a submenu stays open while the pointer crosses another item toward it", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, clock: {}, modules: presets(sent) });
  await app.press("label:Preset list options");
  await app.hover("label:Show >> text:Show");
  await app.waitFor("In use");
  await app.wait(200);
  await app.hover("id:sort-arrow");
  await app.wait(200);
  expect(app.shows("In use")).toBe(true);
  expect(app.shows("Name")).toBe(false);
  await app.hover("In use");
  await app.wait(600);
  expect(app.shows("In use")).toBe(true);
  await app.press("In use");
  await app.waitUntil(() => sent.length === 1);
  expect(sent[0]).toEqual({ cmd: "preset-list", filter: "in-use" });
});

test("a pointer that stops on the way, or goes straight down, opens the item under it", async () => {
  const app = await open("./test/Demo.tsx", { ...wide, clock: {}, modules: presets([]) });
  await app.press("label:Preset list options");
  await app.hover("label:Show >> text:Show");
  await app.waitFor("In use");
  await app.wait(200);
  await app.hover("id:sort-arrow");
  await app.waitFor("Name");
  await app.waitUntil(() => !app.shows("In use"));
  await app.wait(200);
  await app.hover("label:Rows >> text:Rows");
  await app.wait(250);
  expect(app.shows("Detailed")).toBe(true);
});

test("the output menu turns following the system default off", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets(sent) });
  await app.press("label:Output");
  await app.press("Follow system default");
  await app.waitUntil(() => sent.length === 1);
  expect(sent[0]).toEqual({ cmd: "auto-output", on: false });
});

test("a submenu closes a while after the pointer left the menus, and a pending switch goes with it", async () => {
  const app = await open("./test/Demo.tsx", { ...wide, clock: {}, modules: presets([]) });
  await app.press("label:Preset list options");
  await app.hover("label:Show >> text:Show");
  await app.waitFor("In use");
  await app.wait(200);
  await app.hover("id:sort-arrow");
  await app.wait(180);
  await app.hover("32 Hz");
  await app.wait(150);
  expect(app.shows("In use")).toBe(true);
  await app.waitUntil(() => !app.shows("In use"));
  await app.wait(300);
  expect(app.shows("Name")).toBe(false);
});

test("a submenu opened again at once keeps its safe triangle", async () => {
  const app = await open("./test/Demo.tsx", { ...wide, clock: {}, modules: presets([]) });
  await app.press("label:Preset list options");
  await app.hover("label:Show >> text:Show");
  await app.waitFor("In use");
  await app.wait(200);
  await app.hover("label:Rows >> text:Rows");
  await app.waitFor("Detailed");
  await app.hover("label:Show >> text:Show");
  await app.wait(130);
  await app.hover("id:sort-arrow");
  await app.wait(200);
  expect(app.shows("Name")).toBe(false);
});

test("following the system default can be turned off without an output", async () => {
  const sent: Command[] = [];
  const app = await open("./test/NoOutputs.tsx", { ...wide, modules: presets(sent) });
  await app.waitFor("No output devices found");
  await app.press("label:Output");
  await app.press("Follow system default");
  await app.waitUntil(() => sent.length === 1);
  expect(sent[0].cmd).toBe("auto-output");
});

test("a submenu the keyboard opens outlasts the pointer that left another", async () => {
  const app = await open("./test/Demo.tsx", { ...wide, clock: {}, modules: presets([]) });
  await app.press("label:Preset list options");
  await app.hover("label:Show >> text:Show");
  await app.waitFor("In use");
  await app.wait(200);
  await app.hover("32 Hz");
  await app.keyboard.press("up");
  await app.keyboard.press("right");
  await app.wait(600);
  expect(app.shows("Detailed")).toBe(true);
});

test("the keyboard back on the open submenu calls off the pointer's switch", async () => {
  const app = await open("./test/Demo.tsx", { ...wide, clock: {}, modules: presets([]) });
  await app.press("label:Preset list options");
  await app.hover("label:Show >> text:Show");
  await app.waitFor("In use");
  await app.wait(200);
  await app.hover("id:sort-arrow");
  await app.wait(150);
  await app.keyboard.press("up");
  await app.keyboard.press("right");
  await app.wait(600);
  expect(app.shows("In use")).toBe(true);
  expect(app.shows("Name")).toBe(false);
});

test("the keyboard keeps its place in the menus while the status changes", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Busy.tsx", { ...wide, modules: presets(sent) });
  await app.press("label:Preset list options");
  for (const key of ["down", "right", "down"]) await app.keyboard.press(key);
  await app.wait(300);
  await app.keyboard.press("enter");
  await app.waitUntil(() => sent.length === 1);
  expect(sent[0]).toEqual({ cmd: "preset-list", filter: "in-use" });
  await app.press("label:Output");
  for (const key of ["down", "down"]) await app.keyboard.press(key);
  await app.wait(300);
  await app.keyboard.press("enter");
  await app.waitUntil(() => sent.length === 2);
  expect(sent[1]).toEqual({ cmd: "output", name: "b" });
});

test("a preset under the pointer is asked for its bands, the open one is not", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: answering((command) => sent.push(JSON.parse(command))) });
  await app.hover("text:Late Night >> nth=0");
  await app.hover("Sennheiser HD 600");
  await app.waitFor("refused");
  expect(sent).toEqual([{ cmd: "preview", name: "Sennheiser HD 600", file: null, catalog_id: null }]);
});

test("a preview that arrives after the pointer left is dropped", async () => {
  const app = await open("./test/Late.tsx", { ...wide, modules: { "refect-native": { "Session.ask": async () => {
    await new Promise((done) => setTimeout(done, 300));
    return JSON.stringify({ ok: true, data: { bands: [] } });
  } } } });
  await app.hover("Sennheiser HD 600");
  await app.waitFor("previewing", { timeout: 2000 });
  await app.hover("32 Hz");
  await app.waitUntil(() => !app.shows("previewing"));
  await app.hover("Desk Speakers");
  await app.hover("32 Hz");
  await app.wait(600);
  expect(app.shows("previewing")).toBe(false);
});

test("a preview stays while another preset changes", async () => {
  const app = await open("./test/Late.tsx", { ...wide, modules: { "refect-native": { "Session.ask": async () => JSON.stringify({ ok: true, data: { bands: [] } }) } } });
  await app.hover("Sennheiser HD 600");
  await app.waitFor("previewing", { timeout: 2000 });
  await app.wait(600);
  expect(app.shows("previewing")).toBe(true);
});

test("a preview is read again once its preset's contents change", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Replaced.tsx", { ...wide, modules: { "refect-native": { "Session.ask": async (line: string) => {
    sent.push(JSON.parse(line));
    return JSON.stringify({ ok: true, data: { bands: [] } });
  } } } });
  await app.hover("Desk Speakers");
  await app.waitUntil(() => sent.length === 2);
  await app.wait(200);
  expect(sent.map(({ cmd, file }) => [cmd, file])).toEqual([["preview", "desk-speakers.json"], ["preview", "desk-speakers.json"]]);
});

test("a point is taken where it is drawn while it still moves", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Switch.tsx", { width: 780, height: 740, clock: {}, modules: answering((command) => sent.push(JSON.parse(command))) });
  app.clock!.pause();
  while (!app.shows("switched")) await app.clock!.runFor(16);
  await app.drag("id:curve", { x: 0, y: -60 });
  await app.clock!.runFor(100);
  expect(sent.length > 0 && sent.every((command) => command.cmd === "band" && [5, 6].includes(command.index as number))).toBe(true);
});

test("a scrolled list previews the preset under the pointer", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Long.tsx", { ...wide, modules: answering((command) => sent.push(JSON.parse(command))) });
  await app.hover("Preset 2");
  await app.waitUntil(() => sent.length === 1);
  await app.wheel("Preset 2", { x: 0, y: 1500 });
  await app.wait(300);
  const last = Array.from({ length: 80 }, (_, i) => `Preset ${i}`).filter((name) => app.shows(name)).at(-3)!;
  expect(last === "Preset 2").toBe(false);
  await app.hover(last);
  await app.waitUntil(() => sent.at(-1)!.name === last);
});

test("a list scrolled a little under a still pointer previews the row that came there", async () => {
  const sent: Command[] = [];
  const app = await open("./test/LongLate.tsx", { ...wide, modules: { "refect-native": { "Session.ask": async (line: string) => {
    sent.push(JSON.parse(line));
    return JSON.stringify({ ok: true, data: { bands: [] } });
  } } } });
  await app.hover("Preset 2");
  await app.waitUntil(() => sent.length === 1);
  await app.wheel("Preset 2", { x: 0, y: 48 });
  await app.waitUntil(() => sent.length === 2);
  expect(app.shows("Preset 2")).toBe(true);
  expect(sent.map((command) => command.name)).toEqual(["Preset 2", "Preset 3"]);
  await app.waitFor("previewing");
  await app.hover("32 Hz");
  await app.waitUntil(() => !app.shows("previewing"));
});

test("a drag ends when another preset opens", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Swap.tsx", { width: 780, height: 740, modules: answering((command) => sent.push(JSON.parse(command))) });
  await app.drag("id:curve", { x: 0, y: -60 });
  await app.wait(400);
  expect(sent.length > 0 && sent.every((command) => command.opened === 3)).toBe(true);
});

test("a narrow window keeps the presets in a drawer and the actions in a menu", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { width: 780, height: 740, platform: "windows", modules: presets(sent) });
  await app.waitFor("Late Night");
  expect(app.shows("Desk Speakers")).toBe(false);
  expect(app.shows("REVERT")).toBe(false);
  await app.press("label:Preset actions");
  await app.press("Revert");
  await app.waitUntil(() => sent.length === 1);
  expect(sent[0].cmd).toBe("revert");
  await app.press("label:Show presets sidebar");
  await app.press("Desk Speakers");
  await app.waitUntil(() => sent.length === 2);
  expect(sent[1].cmd).toBe("select");
  await app.waitUntil(() => !app.shows("Desk Speakers"));
});

test("a drawer closes as the window grows and stays closed", async () => {
  const app = await open("./test/Demo.tsx", { width: 780, height: 740, platform: "windows", modules: presets([]) });
  await app.press("label:Show presets sidebar");
  await app.waitFor("Desk Speakers");
  await app.setViewport(1360, 820);
  await app.waitFor("label:Hide presets sidebar");
  await app.setViewport(780, 740);
  await app.wait(500);
  expect(app.shows("Desk Speakers")).toBe(false);
});

test("hiding the sidebar is kept as a setting", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets(sent) });
  await app.hover("Presets");
  await app.press("label:Hide presets sidebar");
  await app.waitUntil(() => sent.length === 1);
  expect(sent[0]).toEqual({ cmd: "settings", set: { sidebar_pinned: false } });
});

test("the actions on the preset move in and out of the menu as the window is resized", async () => {
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets([]) });
  await app.waitFor("REVERT");
  await app.setViewport(780, 740);
  await app.waitFor("label:Preset actions");
  expect(app.shows("REVERT")).toBe(false);
  await app.setViewport(1360, 820);
  await app.waitFor("REVERT");
  expect(app.shows("label:Preset actions")).toBe(false);
});

test("the drawer slides, or comes and goes at once with the animation off", async () => {
  for (const [entry, slides] of [["./test/Demo.tsx", true], ["./test/Still.tsx", false]] as const) {
    const app = await open(entry, { width: 780, height: 740, platform: "windows", clock: {}, modules: presets([]) });
    app.clock!.pause();
    await app.press("label:Show presets sidebar");
    await app.clock!.runFor(400);
    expect(app.shows("Desk Speakers")).toBe(true);
    await app.press("label:Close presets drawer");
    await app.clock!.runFor(32);
    expect(app.shows("Desk Speakers")).toBe(slides);
    await app.clock!.runFor(400);
    expect(app.shows("Desk Speakers")).toBe(false);
  }
});

test("the sidebar gives way at once when the window is resized", async () => {
  const app = await open("./test/Demo.tsx", { ...wide, clock: {}, modules: presets([]) });
  await app.waitFor("Desk Speakers");
  app.clock!.pause();
  await app.setViewport(780, 740);
  await app.clock!.runFor(32);
  expect(app.shows("Desk Speakers")).toBe(false);
  await app.press("label:Show presets sidebar");
  await app.clock!.runFor(400);
  await app.setViewport(1360, 820);
  await app.clock!.runFor(32);
  expect(app.shows("label:Close presets drawer")).toBe(false);
  expect(app.shows("label:Hide presets sidebar")).toBe(true);
});

test("a sidebar hidden by something else goes at once", async () => {
  const app = await open("./test/Unpin.tsx", { ...wide, clock: {}, modules: presets([]) });
  app.clock!.pause();
  while (!app.shows("hidden")) await app.clock!.runFor(16);
  await app.clock!.runFor(32);
  expect(app.shows("Desk Speakers")).toBe(false);
});

test("the button slides the docked sidebar away", async () => {
  const app = await open("./test/Taken.tsx", { ...wide, clock: {}, modules: presets([]) });
  await app.hover("Presets");
  app.clock!.pause();
  await app.press("label:Hide presets sidebar");
  await app.clock!.runFor(32);
  expect(app.shows("Desk Speakers")).toBe(true);
  await app.clock!.runFor(300);
  expect(app.shows("Desk Speakers")).toBe(false);
});

test("a resize ends the slide of the docked sidebar", async () => {
  const app = await open("./test/Taken.tsx", { ...wide, clock: {}, modules: presets([]) });
  await app.hover("Presets");
  app.clock!.pause();
  await app.press("label:Hide presets sidebar");
  await app.clock!.runFor(32);
  await app.setViewport(1300, 820);
  await app.clock!.runFor(32);
  expect(app.shows("Desk Speakers")).toBe(false);
});

test("hiding a sidebar that is on its way out asks for nothing", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Taken.tsx", { ...wide, clock: {}, modules: presets(sent) });
  await app.waitFor("Desk Speakers");
  await app.keyboard.press("tab");
  await app.keyboard.press("tab");
  app.clock!.pause();
  await app.keyboard.press("enter");
  await app.clock!.runFor(80);
  expect(sent.length).toBe(1);
  await app.keyboard.press("enter");
  await app.clock!.runFor(400);
  expect(sent).toEqual([{ cmd: "settings", set: { sidebar_pinned: false } }]);
});

test("closing the window leaves Refect running until it is opened again", async () => {
  const app = await open("./test/Tray.tsx", { width: 1120, height: 740, platform: "linux" });
  await app.waitFor("Late Night");
  await app.window("main").pressClose();
  expect(app.windowIds()).toEqual([]);
  expect(app.quit()).toBe(false);
  await app.reopen();
  expect(app.windowIds()).toEqual(["main"]);
  await app.waitFor("Late Night");
});

const PAGE = "https://github.com/wixisse/refect/releases/tag/v9.1.0";
const FOUND = { version: "9.1.0", url: "https://example.com/refect.zip", canInstall: true, shell: false };

async function about(updater: Record<string, unknown>) {
  const app = await open("./test/Demo.tsx", { width: 1120, height: 1600, modules: { "nsh/updater": updater } as any });
  await app.waitFor("Late Night");
  await app.press("SETTINGS");
  await app.press("CHECK FOR UPDATES");
  return app;
}

test("an update is downloaded and then started on request", async () => {
  const done: string[] = [];
  const app = await about({ checkForUpdate: () => FOUND, downloadUpdate: () => void done.push("download"), installOnQuit: () => void done.push("on quit"), installAndRestart: () => new Promise((end) => setTimeout(end, 300, done.push("restart"))) });
  await app.waitFor("Version 9.1.0 available");
  await app.press("INSTALL UPDATE");
  await app.waitFor("RESTART REFECT");
  expect(done).toEqual(["download", "on quit"]);
  await app.press("RESTART REFECT");
  await app.waitFor("INSTALLING");
  expect(done).toEqual(["download", "on quit", "restart"]);
});

test("a failed download says why and can be tried again", async () => {
  const app = await about({ checkForUpdate: () => FOUND, downloadUpdate: () => { throw new Error("no route"); } });
  await app.press("INSTALL UPDATE");
  await app.waitFor("Could not install update; current version unchanged: no route.");
  await app.waitFor("INSTALL UPDATE");
});

test("a failed check says why, and no news says so", async () => {
  let online = false;
  const app = await about({ checkForUpdate: () => { if (!online) throw new Error("offline"); return null; } });
  await app.waitFor("Could not check for updates: offline.");
  online = true;
  await app.press("CHECK FOR UPDATES");
  await app.waitFor("Up to date");
  expect(app.shows("Could not check for updates: offline.")).toBe(false);
});

test("where Refect cannot replace itself the release page opens", async () => {
  const app = await about({ checkForUpdate: () => ({ ...FOUND, canInstall: false }) });
  await app.press("OPEN RELEASE PAGE");
  expect(app.openedUrls()).toEqual([PAGE]);
  await app.failOpenUrls("https://github.com/*");
  await app.press("OPEN RELEASE PAGE");
  await app.waitFor(`Could not open release page: ${PAGE}.`);
});

test("the tray's update item shows the About section", async () => {
  const app = await open("./test/About.tsx", { width: 1120, height: 740 });
  await app.waitFor("CHECK FOR UPDATES");
  await app.waitUntil(() => app.layout("CHECK FOR UPDATES")!.y < 740);
  expect(app.layout("CHECK FOR UPDATES")!.clipped).toBe(false);
});

test("the tray's update item is not left behind the drawer or a question", async () => {
  for (const [width, cover, text] of [[780, "label:Show presets sidebar", "SETTINGS"], [1120, "label:Delete Desk Speakers", "CANCEL"]] as const) {
    const app = await open("./test/AskAbout.tsx", { width, height: 740, clock: {} });
    await app.press(cover);
    await app.waitFor(text);
    await app.clock!.runFor(6000);
    expect(app.shows("CHECK FOR UPDATES")).toBe(true);
    expect(app.shows(text)).toBe(false);
  }
});

test("a long preset name leaves the rest of the tray's tooltip readable", () => {
  const name = "🎧".repeat(100);
  const tip = tooltip(name, true, "9.1.0");
  expect(tip.length <= 127).toBe(true);
  expect(tip.endsWith("🎧… (bypassed) - Update 9.1.0 available")).toBe(true);
  expect(tooltip(name, true, undefined).endsWith("🎧… (bypassed)")).toBe(true);
  expect(tooltip("Late Night", false, undefined)).toBe("Refect: Late Night");
  const asked = Date.now();
  expect(tooltip("x".repeat(20_000), true, "9.1.0").length).toBe(127);
  expect(Date.now() - asked < 200).toBe(true);
});

test("a failed restart keeps the update waiting", async () => {
  const app = await about({ checkForUpdate: () => FOUND, downloadUpdate: () => {}, installOnQuit: () => {}, installAndRestart: () => { throw new Error("disk full"); } });
  await app.press("INSTALL UPDATE");
  await app.press("RESTART REFECT");
  await app.waitFor("Could not restart to install update; Refect will try again on quit: disk full.");
  expect(app.shows("RESTART REFECT")).toBe(true);
});

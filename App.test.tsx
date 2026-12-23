import { expect, open, test } from "nsh/test";

test("the window waits for the session", async () => {
  const app = await open("./Main.tsx", { width: 1120, height: 740 });
  await app.waitFor("Starting");
  expect(app.shows("Starting")).toBe(true);
});

test("the equalizer shows the preset, the output and the apps", async () => {
  const app = await open("./test/Demo.tsx", { width: 1120, height: 740 });
  await app.waitFor("Late Night");
  for (const text of ["STUDIO MONITORS", "Music", "Browser", "16k"]) expect(app.shows(text)).toBe(true);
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
  await app.press("STUDIO MONITORS");
  await app.press("HEADPHONES");
  await app.waitFor("STUDIO MONITORS");
  expect(app.shows("HEADPHONES")).toBe(false);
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
  await app.waitFor("080");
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
  const answer = JSON.stringify({ ok: true, data: { apps: [], outputs: [] } });
  return {
    "refect-native": {
      "Session.ask": async (line: string) => {
        await new Promise((done) => setTimeout(done, 40));
        sent.push(JSON.parse(line));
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

test("the sidebar finds a group by its name and reverts a preset that is not open", async () => {
  const sent: Command[] = [];
  const app = await open("./test/Demo.tsx", { ...wide, modules: presets(sent) });
  await app.type("label:Search presets", "autoeq");
  await app.waitFor("Sony WH-1000XM4");
  expect(app.shows("Desk Speakers")).toBe(false);
  await app.press("label:Revert Sony WH-1000XM4");
  await new Promise((done) => setTimeout(done, 200));
  expect(sent).toEqual([{ cmd: "revert", name: "Sony WH-1000XM4", file: null }]);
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
  expect(sent).toEqual([{ cmd: "delete", name: "Bravo Two · oratory1990", file: "bravo.json" }]);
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

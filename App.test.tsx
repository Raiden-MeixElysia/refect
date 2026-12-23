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

import { type App, open, test } from "nsh/test";

const wide = { width: 1360, height: 820 } as const;
const DEMOS = { light: "./test/Demo.tsx", dark: "./test/Dark.tsx" };

/** Opens the library once it holds the catalog as it is online now; the bundled presets alone prove nothing. */
async function openLibrary(app: App) {
  await app.press("LIBRARY");
  await app.type("label:Search library", "moondrop");
  await app.waitFor("Community", { timeout: 40_000 });
  const stale = app.texts().find((text) => text.startsWith("Could not"));
  if (stale) throw new Error(`the catalog is not the one online: ${stale}`);
  await app.press("BACK");
  await app.press("LIBRARY");
  await app.waitFor("Sennheiser HD 650");
}

for (const colorScheme of ["light", "dark"] as const) {
  test(`equalizer ${colorScheme}`, async () => {
    const app = await open(DEMOS[colorScheme], wide);
    await app.waitFor("Late Night");
    await app.screenshot(`shots/equalizer-${colorScheme}.png`);
  });
}

test("a preset under the pointer", async () => {
  const app = await open("./test/Demo.tsx", wide);
  await app.hover("Sony WH-1000XM4");
  await app.screenshot("shots/hover.png");
});

test("a new preset", async () => {
  const app = await open("./test/New.tsx", wide);
  await app.waitFor("IMPORT FILE");
  await app.screenshot("shots/new.png");
  await app.press("ADVANCED");
  await app.waitFor("16k");
  await app.screenshot("shots/new-advanced.png");
});

test("the library", async () => {
  const app = await open("./test/Demo.tsx", wide);
  await openLibrary(app);
  await app.screenshot("shots/library.png");
});

test("deleting a preset", async () => {
  const app = await open("./test/Demo.tsx", wide);
  await app.press("label:Delete Desk Speakers");
  await app.waitFor("CANCEL");
  await app.screenshot("shots/delete.png");
});

for (const colorScheme of ["light", "dark"] as const) {
  test(`settings ${colorScheme}`, async () => {
    const app = await open(DEMOS[colorScheme], wide);
    await app.press("SETTINGS");
    await app.waitFor("label:Zenburn");
    await app.screenshot(`shots/settings-${colorScheme}.png`);
    await app.hover("label:Rose Pine");
    await app.screenshot(`shots/settings-${colorScheme}-chosen.png`);
    await app.hover("label:Remove link for Headphones");
    await app.screenshot(`shots/settings-${colorScheme}-end.png`);
  });
}

for (const colorScheme of ["light", "dark"] as const) {
  test(`menus ${colorScheme}`, async () => {
    const app = await open(DEMOS[colorScheme], wide);
    await app.press("label:Preset list options");
    await app.hover("label:Show >> text:Show");
    await app.waitFor("In use");
    await app.wait(400);
    await app.screenshot(`shots/submenu-${colorScheme}.png`);
    await app.press("In use");
    await app.press("label:Output");
    await app.wait(400);
    await app.screenshot(`shots/output-${colorScheme}.png`);
  });
}

for (const [name, entry] of [["eq", DEMOS.dark], ["edited", DEMOS.light], ["themes-matrix", "./test/Matrix.tsx"]]) {
  test(`the manual's ${name} picture`, async () => {
    const app = await open(entry, wide);
    await app.waitFor("Late Night");
    await app.screenshot(`docs/images/${name}.png`);
  });
}

test("the manual's settings picture", async () => {
  const app = await open(DEMOS.dark, wide);
  await app.press("SETTINGS");
  await app.waitFor("label:Zenburn");
  await app.screenshot("docs/images/appearance.png");
});

test("the manual's library picture", async () => {
  const app = await open(DEMOS.dark, wide);
  await openLibrary(app);
  await app.screenshot("docs/images/catalog.png");
});

test("the manual's narrow pictures", async () => {
  const app = await open(DEMOS.dark, { width: 780, height: 860 });
  await app.waitFor("Late Night");
  await app.screenshot("docs/images/narrow.png");
  await app.press("label:Show presets sidebar");
  await app.waitFor("Desk Speakers");
  await app.wait(400);
  await app.screenshot("docs/images/narrow-drawer.png");
});

import { open, test } from "nsh/test";

for (const colorScheme of ["light", "dark"] as const) {
  test(`equalizer ${colorScheme}`, async () => {
    const app = await open("./test/Demo.tsx", { width: 1360, height: 820, colorScheme });
    await app.waitFor("Late Night");
    await app.screenshot(`shots/equalizer-${colorScheme}.png`);
  });
}

const wide = { width: 1360, height: 820, colorScheme: "light" } as const;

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
  await app.press("LIBRARY");
  await app.waitFor("Community", { timeout: 40_000 });
  await app.screenshot("shots/library.png");
});

test("deleting a preset", async () => {
  const app = await open("./test/Demo.tsx", wide);
  await app.press("label:Delete Desk Speakers");
  await app.waitFor("CANCEL");
  await app.screenshot("shots/delete.png");
});

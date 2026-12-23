import { open, test } from "nsh/test";

for (const colorScheme of ["light", "dark"] as const) {
  test(`equalizer ${colorScheme}`, async () => {
    const app = await open("./test/Demo.tsx", { width: 1120, height: 740, colorScheme });
    await app.waitFor("Late Night");
    await app.screenshot(`shots/equalizer-${colorScheme}.png`);
  });
}

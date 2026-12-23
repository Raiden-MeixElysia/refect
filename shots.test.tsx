import { open, test } from "nsh/test";

test("equalizer", async () => {
  const app = await open("./Main.tsx", { width: 1120, height: 740 });
  await app.waitFor("Refect");
  await app.screenshot("shots/equalizer.png");
});

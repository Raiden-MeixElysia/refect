import { expect, open, test } from "nsh/test";

test("the equalizer opens with its bypass", async () => {
  const app = await open("./Main.tsx", { width: 1120, height: 740 });
  await app.waitFor("Refect");
  expect(app.shows("Refect")).toBe(true);
});

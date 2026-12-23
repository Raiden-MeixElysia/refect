import "./Demo";
import { untracked } from "nsh";
import { actual, setAutoPreamp, setPreamp } from "../src/session";

setTimeout(() => {
  setPreamp(-1);
  setPreamp(-2);
  setAutoPreamp(true);
  actual.set({ ...untracked(actual)!, error: "done" });
}, 100);

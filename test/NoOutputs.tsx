import "./Demo";
import { untracked } from "nsh";
import { actual } from "../src/session";

actual.set({ ...untracked(actual)!, outputs: [], output: "", output_label: "" });

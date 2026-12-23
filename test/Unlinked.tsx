import "./Demo";
import { actual } from "../src/session";

actual.set({ ...actual()!, autoload: { b: "Desk Speakers" }, linked: false });

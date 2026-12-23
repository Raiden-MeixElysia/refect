import "./Main";
import { colorScheme, effect, reduceMotion } from "nsh";
import { Application } from "nsh/desktop";
import { Session } from "refect-native";
import { start } from "./src/session";

Application.on("quit", () => Session.stop());
start(colorScheme() === "dark", reduceMotion());
effect(() => Session.surroundings(colorScheme() === "dark", reduceMotion()));

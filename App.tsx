import "./Main";
import { colorScheme, effect, reduceMotion } from "nsh";
import { Application } from "nsh/desktop";
import { Session } from "refect-native";

Application.on("quit", () => Session.stop());
Session.start(colorScheme() === "dark", reduceMotion());
effect(() => Session.surroundings(colorScheme() === "dark", reduceMotion()));

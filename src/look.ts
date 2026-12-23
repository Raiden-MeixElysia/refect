import { computed, effect, setColorScheme, setFontScale, setTheme, untracked } from "nsh";
import { copy } from "./copy";
import { clear, message, reject, status } from "./session";
import type { Appearance } from "./session";

const FONTS: Record<string, string> = { sans: "Inter", poppins: "Poppins", noto: "Noto Sans", mono: "ELY Mono" };

/** `#aarrggbb` as CSS writes it. */
export const css = (color: string) => `#${color.slice(3)}${color.slice(1, 3)}`;

/** The design tokens of the window and ELY's controls in these colors. */
function tokensOf({ dark, font, colors }: Appearance) {
  const [page, panel, raised, border, text, faint, accent, ink, ok, err] = (["page", "panel", "panel_hi", "border", "text", "faint", "accent", "ink", "ok", "err"] as const).map((name) => css(colors[name]));
  const [inverse, onInverse] = dark ? [panel, text] : [text, page];
  // Several themes give secondary text the color of titles.
  const quiet = `color-mix(in srgb, ${text} 35%, ${faint})`;
  return {
    "font-sans": FONTS[font],
    background: page,
    foreground: text,
    card: panel,
    "card-foreground": text,
    popover: panel,
    "popover-foreground": text,
    primary: text,
    "primary-foreground": page,
    secondary: panel,
    "secondary-foreground": text,
    muted: raised,
    "muted-foreground": quiet,
    accent,
    "accent-foreground": ink,
    destructive: err,
    border,
    input: border,
    ring: accent,
    "chart-1": accent,
    "chart-2": text,
    "chart-3": quiet,
    "chart-4": faint,
    "chart-5": ok,
    "ely-led-off": raised,
    "ely-inverse": inverse,
    "ely-inverse-foreground": onInverse,
    "ely-inverse-accent": accent,
    "ely-inverse-line": faint,
    "ely-signal": ok,
    "ely-disabled": faint,
    "ely-hatch": faint,
  };
}

/** Keeps the window in the look the session resolves, whoever changes it. */
export function followLook() {
  const latest = computed(() => JSON.stringify(status()?.appearance ?? null));
  effect(() => {
    const look: Appearance | null = JSON.parse(latest());
    if (!look) return;
    untracked(() => {
      try {
        const tokens = tokensOf(look);
        setTheme({ cssVars: { theme: { radius: "12px", "font-mono": "ELY Mono", "font-dot": "Doto" }, light: tokens, dark: tokens } });
        setColorScheme(look.theme === "system" ? "system" : look.dark ? "dark" : "light");
        const scale = look.text_scale * look.user_scale;
        setFontScale(scale === 1 ? "system" : scale);
        queueMicrotask(() => clear("theme"));
      } catch (error) {
        queueMicrotask(() => reject("theme", copy.themeFailed(message(error))));
      }
    });
  });
}

# Themes and appearance

Refect has two independent appearance choices:

1. **Color scheme**: where light/dark comes from — `System`, `Dark`, `Light`, or
   `Omarchy`.
2. **Extra theme**: an optional named palette (46 themes) that can be used in any
   color scheme except Omarchy. `Default` means no extra theme; `Vercel` is the
   first-run default and remains available in the picker.

Changing an extra theme never changes the color scheme and vice versa.

## Color scheme

| Scheme | Behavior |
| --- | --- |
| `System` | Follow the desktop's light/dark preference (read from the desktop settings portal). The selected extra theme (Vercel on first run) supplies its palette; Default uses the built-in palette and your accent. |
| `Dark` | Always the dark palette. |
| `Light` | Always the light palette. |
| `Omarchy` | Follow the theme Omarchy currently has selected, live. The app re-reads `~/.local/state/omarchy/current/theme/colors.toml` every second and whenever settings change. Accent, surfaces, status colors and the plugin all follow it. If the theme file is missing mid-update, the app keeps a built-in dark palette briefly rather than flashing light. |

Omarchy mode hides the extra theme row and the accent swatches; the theme's own accent is
used. `System` in a light desktop is intentionally light; pick `Dark` or `Omarchy`
for a dark window.

## Extra themes

When the color scheme is not Omarchy, the Appearance settings show a **Theme** row with a
compact trigger: a five-band preview strip, the active theme name and a chevron. Clicking
opens an anchored, searchable menu (search by name or id) with a preview strip for every
entry:

- `Default` — no extra theme; uses the built-in light/dark palette with your chosen
  accent (Amber, Blue, Teal or Rose). The accent swatches are visible.
- 46 extra themes — each has its own light and dark palette and accent. The picker
  applies whichever variant matches the resolved light/dark state. While an extra theme
  is active the accent row shows `From <theme>` instead of swatches.

On first run Refect selects **Vercel**. Selecting a theme closes the menu and persists
`theme_pack` in `settings.json`. Search with no matches shows a "No themes match" row.
`Reset appearance` restores the first-run defaults (including Vercel) and closes the
picker.

![Appearance settings with the extra theme picker open](images/appearance.png)

### Theme list

The 46 extra themes are:

Alabaster, AMOLED, Aura, Ayu, Carbonfox, Catppuccin, Catppuccin Frappe,
Catppuccin Macchiato, Cobalt2, Cursor, Cyberdream, Dracula, Dune, E-Ink, Espresso,
Everforest, Flexoki, GitHub, Gruvbox, Kanagawa, Lucent Orng, Material, Matrix, Mercury,
Modus, Monokai, Night Owl, Nord, One Dark, One Dark Pro, Orng, Osaka Jade, Oxocarbon,
Palenight, Poimandres, Rose Pine, Sakura, Shades of Purple, Solarized, Synthwave '84,
Tokyonight, Vercel, Vesper, VS Code, Witch Hazel, Zenburn.

Ids are the lowercase slugs used in `theme_pack` (shown in parentheses):
`alabaster`, `amoled`, `aura`, `ayu`, `carbonfox`, `catppuccin`,
`catppuccin-frappe`, `catppuccin-macchiato`, `cobalt2`, `cursor`, `cyberdream`,
`dracula`, `dune`, `eink`, `espresso`, `everforest`, `flexoki`, `github`,
`gruvbox`, `kanagawa`, `lucent-orng`, `material`, `matrix`, `mercury`,
`modus`, `monokai`, `nightowl`, `nord`, `one-dark`, `onedarkpro`, `orng`,
`osaka-jade`, `oxocarbon`, `palenight`, `poimandres`, `rosepine`, `sakura`,
`shadesofpurple`, `solarized`, `synthwave84`, `tokyonight`, `vercel`, `vesper`,
`vscode`, `witchhazel`, `zenburn`.

The palette data lives in `app/src/theme_data.rs`. Each `ThemePack` stores `light`
and `dark` surface/text/accent/status colors plus two syntax tints used only for
preview strips. Missing deep backgrounds, hover surfaces and faint text are derived in
`view::extra_palette` so every theme has distinct page, card, raised and hover surfaces
in both modes.

### Preview strips

Every theme row and the trigger draw a 36×11 rounded strip in five adjacent bands:

1. page background,
2. card/panel surface,
3. raised surface,
4. first syntax tint (or accent for Default),
5. second syntax tint (or success color for Default).

This mirrors the compact theme pickers of code editors and makes themes easy to scan.

### Applying an extra theme

![Matrix extra theme applied](images/themes-matrix.png)

An extra theme replaces all roles used by the window and the plugin: page/card/raised
surfaces, rail, text/muted/faint, borders, hover/press/track, accent and status colors.
The workspace's pixelated cube mosaic is rebuilt from the new page and accent colors,
the sidebar and dock stay on a plain surface so the texture never bleeds through preset
rows, and the plugin receives the same resolved colors through `status.appearance`.

## Other appearance controls

- **Accent color** — Amber, Blue, Teal, Rose for the built-in palette; replaced by the
  theme accent when an extra theme or Omarchy is active.
- **Interface font** — Sans, Poppins, Noto, Mono. Mono keeps tabular figures for readouts.
- **Text size** — Small (0.94×), Default (1×), Large (1.06×). Layouts wrap/truncate
  instead of colliding and the settings card scrolls when needed.
- **Corner radius** — Sharp, Soft, Round; applies to cards, buttons, fields, switches
  and the plugin popup through `corner_factor`.
- **Graph display** — grid, preamp line, curve fill and spectrum toggles.
- **Text shadow** — weak, centered blurred shadow applied only to the main workspace
  text over the cube backdrop. Settings, chrome, sidebar rows, dock and plugin controls
  stay crisp; the plugin mirrors the toggle for its header text.
- **Animated sidebar** — glide the preset sidebar open and closed with a critically
  damped spring instead of snapping. Window resizing and sidebar motion snap when reduced
  motion is active or this setting is off.
- **Reduced motion** — follows the desktop preference and is shared with the plugin.

## Appearance data contract

`refect-cli appearance` and the plugin consume the same JSON produced by
`view::appearance_data`:

- `dark`: resolved light/dark flag
- `theme`: `system` | `dark` | `light` | `omarchy`
- `theme_pack`: empty for Default, otherwise the theme id
- `theme_pack_name`: `Default` or the display name
- `accent_choice`, `corner`/`corner_factor`, `font`, `text_size`/`text_scale`,
  `user_scale`, `ui_scale`, `reduced_motion`, `text_shadow`
- `colors`: resolved hex colors (`bg`, `page`, `rail`, `panel`, `panel_hi`,
  `border`, `border_soft`, `text`, `muted`, `faint`, `accent`, `accent_text`,
  `switch_on`, `on_knob`, `hover`, `press`, `track`, `knob`, `fill_neutral`,
  `ok`, `warn`, `err`, `ink`, `dither`, `wash`); `dither` and `wash` are the
  deep and light accent tones used to paint the pixelated cube mosaic

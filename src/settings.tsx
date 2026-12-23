import { appInfo, computed, effect, platform, Scroll, signal, Text, untracked, View } from "nsh";
import type { ViewRef } from "nsh";
import type { JSX } from "nsh/jsx-runtime";
import { Button, IconButton, SegmentedControl, Switch } from "ely/ui";
import { Session } from "refect-native";
import { copy } from "./copy";
import { css } from "./look";
import { Search } from "./search";
import { clear, clearAutoload, command, failuresOf, linkKey, message, reject, setAutoload, setAutoPreamp, setLook } from "./session";
import type { Look, Status } from "./session";
import { narrow } from "./slide";
import { check, download, openRelease, restart, step, update, updateError } from "./updates";
import { aboutAsked } from "./window";

const FOLDER = "folder";

interface Theme {
  id: string;
  name: string;
  colors: string[];
}

type Choice = [value: string, name: string];

const SCHEMES: Choice[] = [["system", copy.schemeSystem], ["dark", copy.schemeDark], ["light", copy.schemeLight]];
const OMARCHY: Choice = ["omarchy", copy.schemeOmarchy];
const ACCENTS: Record<string, string> = { amber: copy.accentAmber, blue: copy.accentBlue, teal: copy.accentTeal, rose: copy.accentRose };
const FONTS: Choice[] = [["sans", copy.fontSans], ["mono", copy.fontMono]];
/** Fonts Refect does not ship, which older settings may name. */
const OTHER_FONTS: Choice[] = [["poppins", copy.fontPoppins], ["noto", copy.fontNoto]];
const SIZES: Choice[] = [["small", copy.sizeSmall], ["default", copy.sizeDefault], ["large", copy.sizeLarge]];
const CORNERS: Choice[] = [["sharp", copy.cornerSharp], ["default", copy.cornerDefault], ["round", copy.cornerRound]];
const STYLES: Choice[] = [["bars", copy.vizBars], ["line", copy.vizLine], ["mirror", copy.vizMirror]];

function Section(props: { title: string; children?: JSX.Element }) {
  return (
    <View class={narrow() ? "gap-9" : "flex-row gap-12"}>
      <Text class="-mt-1.5 w-36 text-lg font-semibold text-foreground">{props.title}</Text>
      <View class={narrow() ? "gap-9" : "flex-1 gap-9"}>{props.children}</View>
    </View>
  );
}

function Choose(props: { label: string; choices: Choice[]; value: string; onChoose: (value: string) => void }) {
  return (
    <SegmentedControl
      label={props.label}
      items={props.choices.map(([, name]) => name)}
      value={props.choices.findIndex(([value]) => value === props.value)}
      onChange={(e) => props.onChoose(props.choices[e.index][0])}
    />
  );
}

function Toggle(props: { label: string; on: boolean; onChange: (on: boolean) => void }) {
  return <Switch label={props.label} on={copy.switchOn} off={copy.switchOff} checked={props.on} onChange={(e) => props.onChange(e.value)} />;
}

function ThemeTile(props: { theme: Theme; chosen: boolean }) {
  const name = () => props.theme.name || copy.themeDefault;
  return (
    <View class="group w-32 gap-2" role="radio" accessibilityLabel={name()} accessibilityState={{ checked: props.chosen }} onPress={() => setLook({ theme_pack: props.theme.id })}>
      <View class={`h-12 p-1 rounded-lg border-2 ${props.chosen ? "border-accent" : "border-transparent group-hover:border-border"}`}>
        <View class="flex-1 flex-row rounded-md border border-border overflow-hidden">
          {props.theme.colors.map((color) => <View class="flex-1" style={{ backgroundColor: css(color) }} />)}
        </View>
      </View>
      <Text class={`px-1.5 text-xs truncate ${props.chosen ? "font-semibold text-foreground" : "text-muted-foreground"}`}>{name()}</Text>
    </View>
  );
}

function Swatch(props: { color: string; name: string; chosen: boolean; onPress: () => void }) {
  return (
    <View class={`size-8 p-0.5 rounded-full border-2 ${props.chosen ? "border-foreground" : "border-transparent hover:border-border"}`} role="radio" accessibilityLabel={props.name} accessibilityState={{ checked: props.chosen }} onPress={props.onPress}>
      <View class="flex-1 rounded-full" style={{ backgroundColor: props.color }} />
    </View>
  );
}

/** The accents of the built-in look, or the one its theme brings. */
function Accent(props: { status: Status }) {
  const look = () => props.status.appearance;
  const from = computed(() => (look().theme === "omarchy" ? copy.schemeOmarchy : look().theme_pack === "" ? null : look().theme_pack_name));
  const dark = computed(() => look().dark);
  const accents = computed<{ id: string; color: string }[]>(() => JSON.parse(Session.accents(dark())));
  return (
    <View class="gap-2">
      <Text class="font-mono text-xs uppercase font-medium text-foreground">{copy.accent}</Text>
      {from() === null ? (
        <View class="h-10 flex-row items-center gap-3" role="radiogroup" accessibilityLabel={copy.accent}>
          {accents().map(({ id, color }) => <Swatch color={css(color)} name={ACCENTS[id]} chosen={props.status.look.accent === id} onPress={() => setLook({ accent: id })} />)}
        </View>
      ) : (
        <View class="h-10 flex-row items-center gap-3">
          <View class="size-6 rounded-full bg-accent" />
          <Text class="text-sm text-muted-foreground">{copy.accentFrom(from()!)}</Text>
        </View>
      )}
    </View>
  );
}

/** Every theme as a strip of its colors, in the light or dark that shows now. */
function Themes(props: { status: Status }) {
  const query = signal("");
  const dark = computed(() => props.status.appearance.dark);
  const accent = computed(() => props.status.look.accent);
  const themes = computed<Theme[]>(() => JSON.parse(Session.themes(accent(), dark())));
  const found = computed(() => {
    const wanted = query().trim().toLowerCase();
    return themes().filter(({ id, name }) => [id, name || copy.themeDefault].some((text) => text.toLowerCase().includes(wanted)));
  });
  return (
    <View class="gap-6">
      <Search label={copy.themePlaceholder} value={query()} onChange={(wanted) => query.set(wanted)} />
      <View class="-mx-1.5 flex-row flex-wrap gap-x-4 gap-y-6" role="radiogroup" accessibilityLabel={copy.theme}>
        {found().map((theme) => <ThemeTile theme={theme} chosen={props.status.look.theme_pack === theme.id} />)}
        {found().length === 0 && <Text class="text-sm text-muted-foreground">{copy.themeEmpty}</Text>}
      </View>
    </View>
  );
}

function AppearanceSettings(props: { look: Look; status: Status }) {
  const omarchy = computed(() => props.look.theme === "omarchy");
  const schemes = () => (platform.os === "linux" || omarchy() ? [...SCHEMES, OMARCHY] : SCHEMES);
  const fonts = () => [...FONTS, ...OTHER_FONTS.filter(([font]) => font === props.look.font)];
  return (
    <Section title={copy.appearance}>
      <View class="flex-row flex-wrap gap-9">
        <Choose label={copy.scheme} choices={schemes()} value={props.look.theme} onChoose={(theme) => setLook({ theme: theme as Look["theme"] })} />
        <Accent status={props.status} />
        <Choose label={copy.font} choices={fonts()} value={props.look.font} onChoose={(font) => setLook({ font })} />
        <Choose label={copy.textSize} choices={SIZES} value={props.look.text_size} onChoose={(text_size) => setLook({ text_size })} />
        <Toggle label={copy.sidebarAnimation} on={props.look.sidebar_animation} onChange={(sidebar_animation) => setLook({ sidebar_animation })} />
        {platform.os === "linux" && <Choose label={copy.corner} choices={CORNERS} value={props.look.corner} onChoose={(corner) => setLook({ corner })} />}
      </View>
      {!omarchy() && <Themes status={props.status} />}
      <View class="items-start">
        <Button label={copy.resetLook} variant="outline" size="small" onPress={() => setLook(JSON.parse(Session.defaultLook()))} />
      </View>
    </Section>
  );
}

function GraphSettings(props: { look: Look }) {
  return (
    <View class="flex-row flex-wrap gap-9">
      <Toggle label={copy.grid} on={props.look.show_grid} onChange={(show_grid) => setLook({ show_grid })} />
      <Toggle label={copy.preampLine} on={props.look.show_preamp} onChange={(show_preamp) => setLook({ show_preamp })} />
      <Toggle label={copy.curveFill} on={props.look.fill_curve} onChange={(fill_curve) => setLook({ fill_curve })} />
      <Toggle label={copy.spectrum} on={props.look.show_spectrum} onChange={(show_spectrum) => setLook({ show_spectrum })} />
      {props.look.show_spectrum && <Choose label={copy.spectrumStyle} choices={STYLES} value={props.look.viz} onChoose={(viz) => setLook({ viz })} />}
    </View>
  );
}

/** Whether `output` opens the preset that is open now. */
function LinkToggle(props: { output: string; status: Status }) {
  const failures = failuresOf(linkKey(untracked(() => props.output)));
  return <View>{[failures()].map(() => <Toggle label={copy.autoload(props.status.output_label)} on={props.status.linked} onChange={(on) => setAutoload(props.output, on)} />)}</View>;
}

function PresetSettings(props: { status: Status }) {
  const output = computed(() => props.status.output);
  const labelOf = (name: string) => props.status.outputs.find((known) => known.name === name)?.label ?? name;
  // Compared as text: a new list would take the focus from its keys.
  const saved = computed(() => JSON.stringify(props.status.autoload));
  const links = computed(() => Object.entries<string>(JSON.parse(saved())));
  return (
    <Section title={copy.presetSettings}>
      {output() !== "" && [output()].map((name) => <LinkToggle output={name} status={props.status} />)}
      <View class="gap-3">
        <Text class="text-sm text-muted-foreground">{links().length ? copy.autoloadList : copy.autoloadEmpty}</Text>
        {links().map(([name, preset]) => (
          <View class="group h-10 flex-row items-center gap-6">
            <Text class={`text-base font-semibold text-foreground truncate ${narrow() ? "flex-1" : "w-60"}`}>{labelOf(name)}</Text>
            <Text class="flex-1 text-base text-muted-foreground truncate">{preset}</Text>
            <View class="opacity-0 group-hover:opacity-100 group-focus-within:opacity-100">
              <IconButton glyph="minus" label={copy.autoloadRemove(labelOf(name))} variant="quiet" size="small" onPress={() => setAutoload(name, false)} />
            </View>
          </View>
        ))}
      </View>
      <View class="flex-row gap-6">
        <Button label={copy.rescan} variant="outline" size="small" onPress={() => command("rescan", { cmd: "rescan" })} />
        {links().length > 0 && <Button label={copy.autoloadClear} variant="link" size="small" onPress={clearAutoload} />}
      </View>
    </Section>
  );
}

async function openFolder() {
  clear(FOLDER);
  try {
    await Session.openFolder();
  } catch (error) {
    reject(FOLDER, copy.folderFailed(message(error)));
  }
}

/** The one thing to do about updates now. */
function UpdateButton() {
  if (step() === "ready") return <Button label={copy.updateRestart} variant="primary" size="small" onPress={restart} />;
  if (step() === "installing") return <Button label={copy.updateInstalling} variant="primary" size="small" disabled />;
  if (step() === "checking") return <Button label={copy.updateChecking} variant="outline" size="small" disabled />;
  if (step() !== "available") return <Button label={copy.updateCheck} variant="outline" size="small" onPress={check} />;
  if (update()!.canInstall) return <Button label={copy.updateInstall} variant="primary" size="small" onPress={download} />;
  return <Button label={copy.updateOpen} variant="primary" size="small" onPress={openRelease} />;
}

function Updates() {
  const news = () => (update() ? copy.updateAvailable(update()!.version) : step() === "current" ? copy.updateCurrent : "");
  return (
    <View class="gap-6">
      <View class="-mt-1 flex-row flex-wrap items-baseline gap-x-6 gap-y-2">
        <Text class="text-base text-muted-foreground tabular-nums">{copy.version(appInfo().version ?? "")}</Text>
        {news() !== "" && <Text class="text-base font-semibold text-foreground tabular-nums">{news()}</Text>}
      </View>
      {updateError() !== "" && <Text role="alert" class="text-sm text-destructive">{updateError()}</Text>}
      <View class="flex-row flex-wrap gap-6">
        {[step()].map(() => <UpdateButton />)}
        <Button label={copy.openFolder} variant="outline" size="small" onPress={openFolder} />
      </View>
    </View>
  );
}

/** Everything that is set once and left alone. */
export function Settings(props: { status: Status; onBack: () => void }) {
  let about!: ViewRef;
  const [lookFailures, preampFailures] = [failuresOf("look"), failuresOf("preamp")];
  effect(() => {
    if (!aboutAsked()) return;
    queueMicrotask(() => {
      aboutAsked.set(false);
      about.reveal({ animated: false });
    });
  });
  return (
    <View class="flex-1 gap-9">
      <View class="flex-row items-center gap-9">
        <Text class="flex-1 text-4xl leading-[48px] font-bold text-foreground">{copy.settings}</Text>
        <Button label={copy.back} variant="quiet" onPress={props.onBack} />
      </View>
      <Scroll class="flex-1">
        <View class="gap-24 pt-2 pb-12 pr-6">
          {[lookFailures()].map(() => <AppearanceSettings look={props.status.look} status={props.status} />)}
          <Section title={copy.equalizer}>
            {[lookFailures()].map(() => <GraphSettings look={props.status.look} />)}
            {[preampFailures()].map(() => <Toggle label={copy.autoPreamp} on={props.status.auto_preamp} onChange={setAutoPreamp} />)}
          </Section>
          <PresetSettings status={props.status} />
          <View ref={(view) => (about = view)}>
            <Section title={copy.about}>
              <Updates />
            </Section>
          </View>
        </View>
      </Scroll>
    </View>
  );
}

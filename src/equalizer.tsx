import { computed, effect, List, Scroll, signal, Text, untracked, View, windowSize } from "nsh";
import { BypassToggle } from "ely/audio";
import { DropdownMenu, Fader, Icon, IconButton, Knob, VolumeControl } from "ely/ui";
import { copy, KINDS } from "./copy";
import { Curve } from "./curve";
import { hertz, shortHertz, signed } from "./format";
import { Library } from "./library";
import { CheckItem, Dropdown } from "./menu";
import { advanced, DeleteDialog, endNaming, Naming, PresetActions, Sidebar } from "./presets";
import { appKey, editBand, failuresOf, refused, setApp, setAutoOutput, setBypass, setLook, setOutput, setPreamp, settled, status } from "./session";
import type { App, Band, Output, Status } from "./session";
import { Settings } from "./settings";
import { drawer, page, show } from "./window";
import { Docked, Drawer, narrow, SIDEBAR, slideNext } from "./slide";

/** The least room, in points, that the faders and the dials fit in side by side, and the curve and the apps. */
const ONE_ROW = 880;
const BESIDE = 640;
const GAIN = 24;
const LOG_LOW = Math.log10(20);
const LOG_HIGH = Math.log10(20000);

function Dial(props: { label: string; value: number; min: number; max: number; step: number; shown: string; onChange: (value: number) => void }) {
  return (
    <View class="items-center gap-3">
      <Knob label={props.label} value={props.value} min={props.min} max={props.max} step={props.step} onChange={(e) => props.onChange(e.value)} />
      <Text class="text-sm font-semibold text-foreground tabular-nums">{props.shown}</Text>
      <Text class="text-xs text-muted-foreground">{props.label}</Text>
    </View>
  );
}

function OutputMenu(props: { status: Status }) {
  const names = computed(() => JSON.stringify(props.status.outputs.map((output) => output.name)));
  const named = (name: string) => props.status.outputs.find((output) => output.name === name);
  const chosen = () => props.status.outputs.find((output) => output.selected)?.label ?? (props.status.outputs.length ? copy.output : copy.outputsEmpty);
  return (
    <Dropdown
      align="end"
      trigger={
        <View role="button" accessibilityLabel={copy.output} accessibilityValue={{ text: chosen() }} class="h-12 max-w-[240px] flex-row items-center gap-3 px-3 rounded-lg hover:bg-muted focus-visible:bg-muted">
          <Text class="shrink text-sm font-semibold text-foreground truncate">{chosen()}</Text>
          <Icon glyph="chevronDown" variant="muted" size="small" />
        </View>
      }
    >
      {(JSON.parse(names()) as string[]).map((name) => {
        const output = computed<Output>((last) => named(name) ?? last ?? untracked(() => named(name)!));
        return <CheckItem role="menuitemradio" label={output().label} checked={output().selected} onSelect={() => setOutput(name)} />;
      })}
      <CheckItem class="mt-3" label={copy.followOutput} checked={props.status.auto_output} onSelect={() => setAutoOutput(!untracked(() => props.status.auto_output))} />
    </Dropdown>
  );
}

function Header(props: { status: Status; narrow: boolean; onSidebar: (() => void) | null }) {
  const creating = computed(() => props.status.creating);
  const playing = () => (
    <View class={props.narrow ? "flex-row items-center justify-between gap-6" : "flex-row items-start gap-9"}>
      <View class={props.narrow ? "-ml-3 shrink" : ""}>
        <OutputMenu status={props.status} />
      </View>
      <View class={props.narrow ? "w-40 shrink-0" : "w-56"}>
        <BypassToggle name="Refect" checked={!props.status.bypass} onChange={(e) => setBypass(!e.active)} />
      </View>
    </View>
  );
  return (
    <View class={props.narrow ? "group gap-6" : "group min-h-24 flex-row items-start gap-9"}>
      <View class={props.narrow ? "flex-row items-start gap-3" : "flex-1 flex-row items-start gap-3"}>
        {props.onSidebar && (
          <View class="h-12 justify-center">
            <IconButton glyph="menu" label={copy.showSidebar} variant="quiet" size="small" onPress={props.onSidebar} />
          </View>
        )}
        {creating() ? (
          <Naming />
        ) : (
          <View class={props.narrow ? "flex-1 flex-row gap-3" : "flex-1 gap-3"}>
            <Text class={`text-4xl leading-[48px] font-bold text-foreground truncate ${props.narrow ? "flex-1" : ""}`}>{props.status.preset.name}</Text>
            <PresetActions status={props.status} narrow={props.narrow} />
          </View>
        )}
      </View>
      {playing()}
    </View>
  );
}

/** `VolumeControl` keeps a mute of its own, off at first; `base` is the real mute that stands for. */
function Volume(props: { app: App; onStale: () => void }) {
  const key = appKey(untracked(() => props.app.id));
  const base = signal(untracked(() => props.app.mute));
  const pressed = signal(false);
  const real = () => (props.app.mute ? 0 : props.app.volume);
  const level = computed<number>((last) => (last === undefined || settled(key) ? real() : last));
  const names = () => [copy.appMute(props.app.name), copy.appUnmute(props.app.name)];
  effect(() => {
    if (settled(key) && (base() ? pressed() || !props.app.mute : pressed() !== props.app.mute)) queueMicrotask(props.onStale);
  });
  return (
    <VolumeControl
      label={copy.appVolume(props.app.name)}
      value={level()}
      mute={names()[base() ? 1 : 0]}
      unmute={names()[base() ? 0 : 1]}
      size="small"
      onChange={(e) => {
        const muted = untracked(() => base() !== pressed());
        setApp(props.app.id, muted ? { volume: e.value, mute: false } : { volume: e.value });
        base.set(false);
        pressed.set(false);
      }}
      onMute={(e) => {
        setApp(props.app.id, { mute: untracked(base) !== e.muted });
        pressed.set(e.muted);
      }}
    />
  );
}

function AppVolume(props: { app: App }) {
  const stale = signal(0);
  const failures = failuresOf(appKey(untracked(() => props.app.id)));
  const renew = () => stale.set(untracked(stale) + 1);
  return (
    <View class="gap-2">
      <Text class="text-sm text-foreground truncate">{props.app.name}</Text>
      {[[stale(), failures()]].map(() => <Volume app={props.app} onStale={renew} />)}
    </View>
  );
}

function Apps(props: { status: Status; beside: boolean }) {
  const ids = computed(() => JSON.stringify(props.status.apps.map((app) => app.id)));
  const beside = untracked(() => props.beside);
  const shown = (id: number) => untracked(() => props.status.apps.find((app) => app.id === id)!);
  return (
    <View class={props.beside ? "w-56 gap-6" : "gap-6"}>
      <Text class="text-lg font-semibold text-foreground">{copy.apps}</Text>
      <List
        class={beside ? "flex-1" : ""}
        viewport={beside ? "own" : "parent"}
        contentClass="gap-6"
        each={JSON.parse(ids()) as number[]}
        keyExtractor={String}
        empty={<Text class="text-sm text-muted-foreground">{copy.appsEmpty}</Text>}
      >
        {(row) => {
          const id = computed(() => row());
          return (
            <View>
              {[id()].map((id) => {
                const app = computed<App>((last) => props.status.apps.find((a) => a.id === id) ?? last ?? shown(id));
                return <AppVolume app={app()} />;
              })}
            </View>
          );
        }}
      </List>
    </View>
  );
}

function BandFader(props: { band: Band; selected: boolean; onSelect: () => void }) {
  return (
    <View class="items-center gap-3">
      <Fader
        label={copy.bandGain(props.band.index, hertz(props.band.freq))}
        value={props.band.gain}
        min={-GAIN}
        max={GAIN}
        step={0.1}
        size="small"
        variant={props.selected ? "accent" : "outline"}
        disabled={props.band.kind_key === "off"}
        onChange={(e) => {
          props.onSelect();
          editBand(props.band.index, { gain: e.value });
        }}
      />
      <Text class="text-xs text-muted-foreground tabular-nums" onPress={props.onSelect}>{shortHertz(props.band.freq)}</Text>
    </View>
  );
}

function Controls(props: { status: Status; oneRow: boolean; selected: number; onSelect: (index: number) => void }) {
  const bands = () => props.status.preset.bands;
  const band = () => bands()[props.selected - 1];
  const count = computed(() => bands().length);
  const preamp = () => <Dial label={copy.preamp} value={props.status.preset.preamp} min={-GAIN} max={GAIN} step={0.1} shown={signed(props.status.preset.preamp)} onChange={setPreamp} />;
  return (
    <View class={props.oneRow ? "flex-row items-end justify-between gap-9" : "gap-9"}>
      {props.oneRow && preamp()}
      <View class={props.oneRow ? "flex-1 flex-row justify-between" : "flex-row justify-between"}>
        {Array.from({ length: count() }, (_, i) => (
          <BandFader band={bands()[i]} selected={props.selected === i + 1} onSelect={() => props.onSelect(i + 1)} />
        ))}
      </View>
      <View class="gap-6">
        <DropdownMenu
          label={copy.kind}
          trigger={KINDS.find((kind) => kind.key === band().kind_key)?.name}
          variant="quiet"
          size="small"
          items={KINDS.map((kind) => kind.name)}
          value={KINDS.findIndex((kind) => kind.key === band().kind_key)}
          onChange={(e) => editBand(props.selected, { kind: KINDS[e.index].key })}
        />
        <View class={props.oneRow ? "flex-row gap-6" : "flex-row justify-between"}>
          {!props.oneRow && preamp()}
          <Dial label={copy.frequency} value={Math.log10(band().freq)} min={LOG_LOW} max={LOG_HIGH} step={0} shown={hertz(band().freq)} onChange={(v) => editBand(props.selected, { freq: Math.round(10 ** v) })} />
          <Dial label={copy.gain} value={band().gain} min={-GAIN} max={GAIN} step={0.1} shown={signed(band().gain)} onChange={(gain) => editBand(props.selected, { gain })} />
          <Dial label={copy.q} value={Math.log10(band().q)} min={-1} max={Math.log10(20)} step={0} shown={band().q.toFixed(2)} onChange={(v) => editBand(props.selected, { q: Math.round(10 ** v * 100) / 100 })} />
        </View>
      </View>
    </View>
  );
}

function Problems(props: { text: string }) {
  return <Text role="alert" class="text-sm text-destructive">{props.text}</Text>;
}

/** The equalizer: its response, its bands, where it plays and what it equalizes. */
export function EqualizerScreen() {
  const selected = signal(1);
  const home = () => show("equalizer");
  const docked = computed(() => !narrow() && status()?.look.sidebar_pinned === true);
  const room = computed(() => windowSize().width - (docked() ? SIDEBAR : 0) - (narrow() ? 64 : 96));
  const oneRow = computed(() => room() >= ONE_ROW);
  const beside = computed(() => room() >= BESIDE);
  const pin = (sidebar_pinned: boolean) => {
    if (untracked(status)!.look.sidebar_pinned === sidebar_pinned) return;
    slideNext();
    setLook({ sidebar_pinned });
  };
  effect(() => {
    if (!narrow()) queueMicrotask(() => drawer.set(false));
  });
  const sidebar = (drawn: boolean) => (
    <Sidebar status={now()} drawn={drawn} onBrowse={() => show("library")} onSettings={() => show("settings")} onOpen={home} onHide={() => (drawn ? drawer.set(false) : pin(false))} />
  );
  const creating = computed(() => status()?.creating === true);
  /** A new preset is only named and given a start until the user asks for its bands. */
  const plain = computed(() => creating() && !advanced());
  effect(() => {
    if (!creating()) queueMicrotask(endNaming);
  });
  const ready = computed(() => status() !== null);
  const now = () => status()!;
  const problems = computed(() => [...new Set([status()?.error, ...Object.values(refused())])].filter(Boolean).join("\n"));
  return (
    <View class="flex-1">
      {ready() ? (
        <View class="flex-1 flex-row">
          {narrow() ? (
            <Drawer open={drawer()} onClose={() => drawer.set(false)}>{() => sidebar(true)}</Drawer>
          ) : (
            <Docked open={docked()}>{() => sidebar(false)}</Docked>
          )}
          <View class={narrow() ? "flex-1 p-8 gap-9" : `flex-1 p-12 gap-12 ${docked() ? "ml-72" : ""}`}>
            {page() === "library" ? (
              <Library status={now()} onBack={home} />
            ) : page() === "settings" ? (
              <Settings status={now()} onBack={home} />
            ) : (
              <Scroll class={problems() !== "" ? "flex-1" : narrow() ? "flex-1 -mb-8" : "flex-1 -mb-12"} contentClass={`grow ${oneRow() ? "gap-12" : "gap-9"} ${narrow() ? "pb-8" : "pb-12"}`}>
                <Header status={now()} narrow={narrow()} onSidebar={docked() ? null : () => (untracked(narrow) ? drawer.set(true) : pin(true))} />
                {!plain() && (
                  <View class={beside() ? "flex-1 min-h-[216px] flex-row gap-12" : "flex-1 min-h-[200px]"}>
                    <Curve selected={selected()} onSelect={(index) => selected.set(index)} />
                    {beside() && <Apps status={now()} beside />}
                  </View>
                )}
                {!plain() && <Controls status={now()} oneRow={oneRow()} selected={selected()} onSelect={(index) => selected.set(index)} />}
                {!plain() && !beside() && <Apps status={now()} beside={false} />}
              </Scroll>
            )}
            {problems() !== "" && <Problems text={problems()} />}
          </View>
        </View>
      ) : (
        <View class="flex-1 items-center justify-center">
          {problems() !== "" ? <Problems text={problems()} /> : <Text class="text-muted-foreground">{copy.starting}</Text>}
        </View>
      )}
      <DeleteDialog />
    </View>
  );
}

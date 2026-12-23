import { Canvas, cleanup, computed, createAnimatedValue, effect, reduceMotion, signal, token, untracked, View } from "nsh";
import type { AnimatedValue } from "nsh";
import { Equalizer, Session } from "refect-native";
import { copy, KINDS } from "./copy";
import { shortHertz } from "./format";
import { editBand, editing, opened, previewed, rate, status } from "./session";
import type { Band } from "./session";

const POINTS = 160;
const RANGE = 24;
const BARS = 24;
const BANDS = 10;
const REACH = 26;
const FRAME = 33;
/** Filters without a gain; their points stay on the zero line. */
const GAINLESS = ["lo-pass", "hi-pass", "bandpass", "notch", "allpass"];
const TICKS = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000];

function freqAt(share: number) {
  return 20 * 1000 ** share;
}

/** How far a band's halo grows while its range is at its loudest. */
const HALO = 22;
const FADE = 180;

/** Springs to `to`, sooner for the lows than for the highs (`share` 0 to 1), so a change runs along the curve. */
function flow(value: AnimatedValue, to: number, share: number) {
  if (reduceMotion()) return value.set(to);
  const stiffness = 320 - 210 * share;
  value.spring(to, { stiffness, damping: 1.5 * Math.sqrt(stiffness) });
}

const fade = (value: AnimatedValue, to: number) => (reduceMotion() ? value.set(to) : void value.timing(to, { duration: FADE }));

/** Where a spectrum bar sits; the engine's bars run from 40 Hz to 14 kHz. */
const barAt = (bar: number) => shareOf(40 * 350 ** (bar / (BARS - 1)));
const shareOf = (freq: number) => Math.log(freq / 20) / Math.log(1000);
const clamp = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value));
const barNear = (freq: number) => Math.round(clamp((Math.log(freq / 40) / Math.log(350)) * (BARS - 1), 0, BARS - 1));
/** Where a gain sits, from 0 at the top to 1 at the bottom. */
const depthOf = (db: number) => (1 - clamp(db, -RANGE, RANGE) / RANGE) / 2;

const gainOf = (band: Band) => (GAINLESS.includes(band.kind_key) ? 0 : band.gain);

/** The response over the live spectrum; its points are the bands. */
export function Curve(props: { selected: number; onSelect: (index: number) => void }) {
  const depths = Array.from({ length: POINTS }, () => createAnimatedValue(0.5));
  /** Nothing sounds above half the sample rate, so the curve ends there. */
  const end = () => Math.min(1, shareOf(rate() / 2));
  const bars = Array.from({ length: BARS }, () => createAnimatedValue(0));
  const size = signal({ width: 1, height: 1 });
  const look = () => status()?.look;
  const bands = () => (status()?.preset.bands ?? []).filter((band) => band.kind_key !== "off");
  /** A press on the preset open then: where it went down and is now, the bands it can take, and the one it holds with the place that one was seen at. */
  type Press = {
    opened: number | undefined;
    bands: Band[];
    x: number;
    y: number;
    now: { x: number; y: number };
    lifted: boolean;
    held: { band: Band; from: { x: number; y: number } } | null;
    across: boolean;
    along: boolean;
  };
  let press: Press | null = null;

  const spots = Array.from({ length: BANDS }, (_, i) => ({ x: createAnimatedValue((i + 0.5) / BANDS), y: createAnimatedValue(0.5) }));
  /** How far the curve of the preset under the pointer is from this one, and how much of it shows. */
  const apart = Array.from({ length: POINTS }, () => createAnimatedValue(0));
  const ghost = createAnimatedValue(0);
  const solid = createAnimatedValue(1);
  const lively = createAnimatedValue(1);

  function depthsOf(shape: Band[]) {
    const values = shape.flatMap((b) => [b.freq, b.gain, b.q, KINDS.findIndex((kind) => kind.key === b.kind_key)]);
    const freqs = depths.map((_, i) => freqAt((i / (POINTS - 1)) * end()));
    return Equalizer.response(0, values, freqs, rate()).map(depthOf);
  }

  /** What the curve is drawn from; other changes of the status leave its motion alone. */
  const shape = computed(() => JSON.stringify(status() && { bypass: status()!.bypass, bands: status()!.preset.bands }));
  const now = computed(() => JSON.parse(shape()) as { bypass: boolean; bands: Band[] } | null);
  /** Where the curve is heading. */
  const goal = computed(() => now() && (now()!.bypass ? depths.map(() => 0.5) : depthsOf(now()!.bands)));
  // Under the user's hand it follows at once.
  const move = (value: AnimatedValue, to: number, share: number) => (untracked(editing) ? value.set(to) : flow(value, to, share));

  function moveSpot(band: Band, i: number) {
    const share = shareOf(band.freq);
    move(spots[i].x, share, share);
    move(spots[i].y, depthOf(gainOf(band)), share);
  }

  effect(() => {
    const to = goal();
    if (!to) return;
    depths.forEach((depth, i) => move(depth, to[i], i / (POINTS - 1)));
    now()!.bands.forEach(moveSpot);
    fade(lively, now()!.bypass ? 0.35 : 1);
  });

  // The preview parts from the curve as it is drawn, and folds back onto it.
  effect(() => {
    const [to, bands] = [goal(), previewed()];
    if (!to) return;
    fade(solid, bands ? 0.25 : 1);
    fade(ghost, bands ? 1 : 0);
    const aim = bands ? depthsOf(bands) : to;
    apart.forEach((value, i) => move(value, aim[i] - to[i], i / (POINTS - 1)));
  });

  const shown = bars.map(() => 0);
  const metered = computed(() => look()?.show_spectrum === true);
  effect(() => {
    if (!metered()) return;
    const meter = setInterval(() => {
      const levels = Session.spectrum();
      bars.forEach((bar, i) => {
        const level = levels[i] ?? 0;
        if (level === shown[i]) return;
        shown[i] = level;
        if (untracked(reduceMotion)) bar.set(level);
        else bar.timing(level, { duration: FRAME });
      });
    }, FRAME);
    cleanup(() => clearInterval(meter));
  });

  /** Stops the points to see where they are drawn and takes the nearest; the others go on. */
  async function grab(x: number, y: number) {
    letGo();
    const mine: Press = (press = { opened: opened(), bands: untracked(bands), x, y, now: { x, y }, lifted: false, held: null, across: false, along: false });
    const seen = await Promise.all(spots.map((spot) => Promise.all([spot.x.stop(), spot.y.stop()])));
    const { width, height } = untracked(size);
    const near = mine.bands
      .map((band) => ({ band, from: { x: seen[band.index - 1][0].value, y: seen[band.index - 1][1].value } }))
      .map((point) => ({ ...point, away: Math.hypot(point.from.x * width - x, point.from.y * height - y) }))
      .sort((a, b) => a.away - b.away)[0];
    const current = press === mine && opened() === mine.opened;
    if (current && near && near.away <= REACH) mine.held = near;
    untracked(now)?.bands.forEach((band, i) => i + 1 !== press?.held?.band.index && moveSpot(band, i));
    if (!current) return;
    if (near) props.onSelect(near.band.index);
    drag(mine.now.x, mine.now.y);
    if (mine.lifted) letGo();
  }

  /** Moves the held band as far as the pointer went; a direction not taken stays as it was. */
  function drag(x: number, y: number) {
    if (!press) return;
    if (opened() !== press.opened) return letGo();
    press.now = { x, y };
    if (!press.held) return;
    const { band, from } = press.held;
    press.across ||= x !== press.x;
    press.along ||= y !== press.y && !GAINLESS.includes(band.kind_key);
    const freq = Math.round(freqAt(clamp(from.x + (x - press.x) / size().width, 0, 1)));
    const gain = Math.round((1 - 2 * clamp(from.y + (y - press.y) / size().height, 0, 1)) * RANGE * 10) / 10;
    if (press.across || press.along) editBand(band.index, { ...(press.across && { freq }), ...(press.along && { gain }) });
  }

  /** Ends the press; the point it held goes to its place. */
  function letGo() {
    const index = press?.held?.band.index;
    press = null;
    if (index) moveSpot(untracked(now)!.bands[index - 1], index - 1);
  }

  /** A press let go before its point was found still counts. */
  function release() {
    if (press?.held) letGo();
    else if (press) press.lifted = true;
  }

  return (
    <View class="flex-1 gap-3">
      <View
        testID="curve"
        class="flex-1"
        accessibilityLabel={copy.curve}
        onLayout={(e) => size.set(e.bounds.size)}
        onStartShouldSetResponder={() => true}
        onResponderGrant={(e) => void grab(e.locationX, e.locationY)}
        onResponderMove={(e) => drag(e.locationX, e.locationY)}
        onResponderRelease={release}
        onResponderTerminate={letGo}
      >
        <Canvas
          class="absolute inset-0"
          draw={(cx, { width, height }) => {
            const step = (barAt(1) - barAt(0)) * width;
            const viz = look()?.viz;
            if (metered() && viz === "line") {
              cx.strokeStyle = token("chart-4");
              cx.lineWidth = 2;
              cx.beginPath();
              bars.forEach((bar, i) => cx.lineTo(barAt(i) * width, bar.mul(-height).add(height)));
              cx.stroke();
            } else if (metered()) {
              const [foot, share] = viz === "mirror" ? [height / 2, height / 2] : [height, height];
              cx.fillStyle = token("muted");
              bars.forEach((bar, i) => cx.fillRect(barAt(i) * width - step / 2 + 3, bar.mul(-share).add(foot), step - 6, bar.mul(height)));
            }
            cx.fillStyle = token("border");
            cx.fillRect(0, height / 2, width, 1);
            if (look()?.show_grid) {
              TICKS.slice(1, -1).forEach((freq) => cx.fillRect(shareOf(freq) * width, 0, 1, height));
              [-RANGE / 2, RANGE / 2].forEach((db) => cx.fillRect(0, depthOf(db) * height, width, 1));
            }
            const preamp = status()?.preset.preamp ?? 0;
            if (look()?.show_preamp && !status()?.bypass && preamp !== 0) {
              cx.fillStyle = token("accent");
              cx.fillRect(0, depthOf(preamp) * height, width, 1);
            }
            if (look()?.fill_curve) {
              cx.beginPath();
              cx.moveTo(0, height / 2);
              depths.forEach((depth, i) => cx.lineTo((i / (POINTS - 1)) * end() * width, depth.mul(height)));
              cx.lineTo(end() * width, height / 2);
              cx.closePath();
              cx.globalAlpha = solid.mul(0.08);
              cx.fillStyle = token("foreground");
              cx.fill();
            }
            cx.globalAlpha = solid;
            cx.strokeStyle = token(status()?.bypass ? "muted-foreground" : "foreground");
            cx.lineWidth = 3;
            cx.lineJoin = "round";
            cx.beginPath();
            depths.forEach((depth, i) => cx.lineTo((i / (POINTS - 1)) * end() * width, depth.mul(height)));
            cx.stroke();
            cx.globalAlpha = ghost;
            cx.strokeStyle = token("accent");
            cx.beginPath();
            apart.forEach((away, i) => cx.lineTo((i / (POINTS - 1)) * end() * width, depths[i].add(away).mul(height)));
            cx.stroke();
          }}
        />
        <Canvas
          class="absolute inset-0"
          draw={(cx, { width, height }) => {
            for (const band of bands()) {
              const spot = spots[band.index - 1];
              const [x, y] = [spot.x.mul(width), spot.y.mul(height)];
              const chosen = band.index === props.selected;
              if (metered()) {
                cx.globalAlpha = lively.mul(solid).mul(0.12);
                cx.beginPath();
                cx.arc(x, y, bars[barNear(band.freq)].mul(HALO).add(6), 0, Math.PI * 2);
                cx.fillStyle = token("foreground");
                cx.fill();
              }
              cx.globalAlpha = lively.mul(solid);
              cx.beginPath();
              cx.arc(x, y, chosen ? 9 : 6, 0, Math.PI * 2);
              cx.fillStyle = token(chosen ? "accent" : "background");
              cx.fill();
              cx.lineWidth = 2;
              cx.strokeStyle = token(chosen ? "background" : "foreground");
              cx.stroke();
            }
            cx.globalAlpha = 1;
            cx.fillStyle = token("muted-foreground");
            cx.font = `12px ${token("font-sans")}`;
            cx.textBaseline = "top";
            cx.fillText(`+${RANGE}`, 0, 0);
          }}
        />
      </View>
      <Canvas
        class="h-4"
        draw={(cx, { width }) => {
          cx.fillStyle = token("muted-foreground");
          cx.font = `12px ${token("font-sans")}`;
          cx.textBaseline = "top";
          TICKS.forEach((freq, i) => {
            cx.textAlign = i === 0 ? "left" : i === TICKS.length - 1 ? "right" : "center";
            cx.fillText(shortHertz(freq), shareOf(freq) * width, 0);
          });
        }}
      />
    </View>
  );
}

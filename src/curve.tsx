import { Canvas, cleanup, computed, createAnimatedValue, effect, signal, token, View } from "nsh";
import { Equalizer, Session } from "refect-native";
import { copy, KINDS } from "./copy";
import { shortHertz } from "./format";
import { editBand, rate, status } from "./session";
import type { Band } from "./session";

const POINTS = 160;
const RANGE = 24;
const BARS = 24;
const REACH = 26;
const FRAME = 33;
/** Filters without a gain; their points stay on the zero line. */
const GAINLESS = ["lo-pass", "hi-pass", "bandpass", "notch", "allpass"];
const TICKS = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000];

function freqAt(share: number) {
  return 20 * 1000 ** share;
}

/** Where a spectrum bar sits; the engine's bars run from 40 Hz to 14 kHz. */
const barAt = (bar: number) => shareOf(40 * 350 ** (bar / (BARS - 1)));
const shareOf = (freq: number) => Math.log(freq / 20) / Math.log(1000);
const clamp = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value));
/** Where a gain sits, from 0 at the top to 1 at the bottom. */
const depthOf = (db: number) => (1 - clamp(db, -RANGE, RANGE) / RANGE) / 2;

/** The response over the live spectrum; its points are the bands. */
export function Curve(props: { selected: number; onSelect: (index: number) => void }) {
  const depths = Array.from({ length: POINTS }, () => createAnimatedValue(0.5));
  /** Nothing sounds above half the sample rate, so the curve ends there. */
  const end = () => Math.min(1, shareOf(rate() / 2));
  const bars = Array.from({ length: BARS }, () => createAnimatedValue(0));
  const size = signal({ width: 1, height: 1 });
  const look = () => status()?.look;
  const bands = () => (status()?.preset.bands ?? []).filter((band) => band.kind_key !== "off");
  let held: { band: Band; x: number; y: number; across: boolean; along: boolean } | null = null;

  effect(() => {
    const now = status();
    if (!now) return;
    const values = now.preset.bands.flatMap((b) => [b.freq, b.gain, b.q, KINDS.findIndex((kind) => kind.key === b.kind_key)]);
    const freqs = depths.map((_, i) => freqAt((i / (POINTS - 1)) * end()));
    const levels = Equalizer.response(0, values, freqs, rate());
    depths.forEach((depth, i) => depth.set(now.bypass ? 0.5 : depthOf(levels[i])));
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
        bar.timing(level, { duration: FRAME });
      });
    }, FRAME);
    cleanup(() => clearInterval(meter));
  });

  const gainOf = (band: Band) => (GAINLESS.includes(band.kind_key) ? 0 : band.gain);
  const place = (band: Band) => ({ x: shareOf(band.freq) * size().width, y: depthOf(gainOf(band)) * size().height });

  function grab(x: number, y: number) {
    const near = bands()
      .map((band) => ({ band, away: Math.hypot(place(band).x - x, place(band).y - y) }))
      .sort((a, b) => a.away - b.away)[0];
    held = near && near.away <= REACH ? { band: near.band, x, y, across: false, along: false } : null;
    if (near) props.onSelect(near.band.index);
  }

  /** Moves the held band as far as the pointer went; a direction not taken stays as it was. */
  function drag(x: number, y: number) {
    if (!held) return;
    const { band } = held;
    held.across ||= x !== held.x;
    held.along ||= y !== held.y && !GAINLESS.includes(band.kind_key);
    const from = place(band);
    const freq = Math.round(freqAt(clamp((from.x + x - held.x) / size().width, 0, 1)));
    const gain = Math.round((1 - 2 * clamp((from.y + y - held.y) / size().height, 0, 1)) * RANGE * 10) / 10;
    if (held.across || held.along) editBand(band.index, { ...(held.across && { freq }), ...(held.along && { gain }) });
  }

  return (
    <View class="flex-1 gap-3">
      <View
        testID="curve"
        class="flex-1"
        accessibilityLabel={copy.curve}
        onLayout={(e) => size.set(e.bounds.size)}
        onStartShouldSetResponder={() => true}
        onResponderGrant={(e) => grab(e.locationX, e.locationY)}
        onResponderMove={(e) => drag(e.locationX, e.locationY)}
        onResponderRelease={() => (held = null)}
        onResponderTerminate={() => (held = null)}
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
              cx.globalAlpha = 0.08;
              cx.fillStyle = token("foreground");
              cx.fill();
              cx.globalAlpha = 1;
            }
            cx.strokeStyle = token(status()?.bypass ? "muted-foreground" : "foreground");
            cx.lineWidth = 3;
            cx.lineJoin = "round";
            cx.beginPath();
            depths.forEach((depth, i) => cx.lineTo((i / (POINTS - 1)) * end() * width, depth.mul(height)));
            cx.stroke();
          }}
        />
        <Canvas
          class="absolute inset-0"
          draw={(cx) => {
            for (const band of bands()) {
              const { x, y } = place(band);
              const chosen = band.index === props.selected;
              cx.beginPath();
              cx.arc(x, y, chosen ? 9 : 6, 0, Math.PI * 2);
              cx.fillStyle = token(chosen ? "accent" : "background");
              cx.fill();
              cx.lineWidth = 2;
              cx.strokeStyle = token(chosen ? "background" : "foreground");
              cx.stroke();
            }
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

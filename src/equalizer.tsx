import { Canvas, token, View } from "nsh";
import { Fader } from "ely/ui";
import { BypassToggle } from "ely/audio";
import { Equalizer } from "refect-native";

const POINTS = 160;
const RANGE = 24;
const FREQS = Array.from({ length: POINTS }, (_, i) => 20 * 1000 ** (i / (POINTS - 1)));
const BANDS = [105, 5, 0.7, 2, 1000, -3, 1.2, 1, 8000, 4, 0.9, 1];

/** The equalizer: its response over a row of faders. */
export function EqualizerScreen() {
  const levels = Equalizer.response(0, BANDS, FREQS);
  return (
    <View class="flex-1 p-12 gap-12">
      <Canvas
        class="flex-1"
        draw={(cx, { width, height }) => {
          cx.strokeStyle = token("foreground");
          cx.lineWidth = 3;
          cx.lineJoin = "round";
          cx.beginPath();
          levels.forEach((db, i) => cx.lineTo((i / (POINTS - 1)) * width, height / 2 - (db / RANGE) * (height / 2)));
          cx.stroke();
        }}
      />
      <View class="flex-row justify-between items-end">
        {[0, 1, 2].map((band) => (
          <Fader label={`${BANDS[band * 4]} Hz`} value={BANDS[band * 4 + 1]} min={-RANGE} max={RANGE} step={0.1} />
        ))}
        <BypassToggle name="Refect" checked={false} />
      </View>
    </View>
  );
}

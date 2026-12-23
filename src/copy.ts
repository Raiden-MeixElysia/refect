export const copy = {
  preamp: "Preamp",
  frequency: "Frequency",
  gain: "Gain",
  q: "Q",
  output: "Output",
  apps: "Apps",
  appsEmpty: "No apps playing",
  outputsEmpty: "No output devices found",
  starting: "Starting",
  curve: "Equalizer response curve. Drag a band point to change its frequency and gain.",
  bandGain: (band: number, freq: string) => `Band ${band} gain at ${freq}`,
  kind: "Filter type",
  appVolume: (app: string) => `Volume for ${app}`,
  appMute: (app: string) => `Mute ${app}`,
  appUnmute: (app: string) => `Unmute ${app}`,
};

/** Filter types in the order of the kind index `Equalizer.response` takes, with the names commands take. */
export const KINDS = [
  { key: "off", name: "Off" },
  { key: "bell", name: "Bell" },
  { key: "lo-shelf", name: "Low shelf" },
  { key: "hi-shelf", name: "High shelf" },
  { key: "lo-pass", name: "Low pass" },
  { key: "hi-pass", name: "High pass" },
  { key: "bandpass", name: "Bandpass" },
  { key: "notch", name: "Notch" },
  { key: "allpass", name: "Allpass" },
];

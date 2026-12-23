export const signed = (value: number) => (Math.abs(value) < 0.05 ? "0" : `${value > 0 ? "+" : "−"}${Math.abs(value).toFixed(1)}`);
export const hertz = (freq: number) => (freq < 1000 ? `${Math.round(freq)} Hz` : `${+(freq / 1000).toFixed(2)} kHz`);
export const shortHertz = (freq: number) => (freq < 1000 ? `${Math.round(freq)}` : `${+(freq / 1000).toFixed(1)}k`);

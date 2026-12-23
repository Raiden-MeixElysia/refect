import { cleanup, computed, createAnimatedValue, effect, LayoutAnimation, reduceMotion, signal, untracked, View, windowSize } from "nsh";
import { Dialog } from "nsh/base";
import type { JSX } from "nsh/jsx-runtime";
import { copy } from "./copy";
import { status } from "./session";

/** Under this window width the sidebar is a drawer and the actions on the preset are in a menu. */
const NARROW = 1100;
export const SIDEBAR = 288;
const GLIDE = 240;

export const narrow = computed(() => windowSize().width < NARROW);
const moves = computed(() => status()?.look.sidebar_animation === true && !reduceMotion());

/** Where a panel is, from 0 (gone) to 1, and whether any of it is there; a change that is not `asked` for takes it there at once. */
function slide(open: () => boolean, asked: () => boolean) {
  const at = createAnimatedValue(untracked(open) ? 1 : 0);
  const there = signal(untracked(open));
  let live = true;
  cleanup(() => (live = false));
  const settle = () => live && there.set(untracked(open));
  const jump = () => {
    at.set(untracked(open) ? 1 : 0);
    queueMicrotask(settle);
  };
  effect(() => {
    const to = open() ? 1 : 0;
    if (to) queueMicrotask(settle);
    const glides = moves();
    if (asked() && glides) at.timing(to, { duration: GLIDE }).then(({ finished }) => finished && settle());
    else jump();
  });
  return { there, offset: at.mul(SIDEBAR).sub(SIDEBAR), at, jump };
}

let pinning = false;

/** Has the docked sidebar slide at its next change, and what is beside it move along. */
export function slideNext() {
  pinning = true;
  if (untracked(moves)) LayoutAnimation.configureNext({ duration: GLIDE, create: { type: "easeIn", property: "opacity" }, update: { type: "easeInEaseOut" } });
}

/** The sidebar beside the page. */
export function Docked(props: { open: boolean; children: () => JSX.Element }) {
  const asked = () => {
    const now = pinning;
    pinning = false;
    return now;
  };
  const { there, offset, jump } = slide(() => props.open, asked);
  // The page beside it takes its place at once then.
  effect(() => {
    windowSize();
    jump();
  });
  return (
    <View class="absolute inset-y-0 left-0" style={{ transform: [{ translateX: offset }] }}>
      {there() && props.children()}
    </View>
  );
}

/** The sidebar over the page, on a backdrop that closes it. */
export function Drawer(props: { open: boolean; onClose: () => void; children: () => JSX.Element }) {
  const { there, offset, at } = slide(() => props.open, () => true);
  return (
    <Dialog open={there()} animation="none" closeOnEscape={false} closeOnBackdropPress={false} accessibilityLabel={copy.presets} class="absolute inset-0" onCancel={props.onClose}>
      <View testID="scrim" class="absolute inset-0 bg-foreground/20" style={{ opacity: at }} onPress={props.onClose} />
      <View class="absolute inset-y-0 left-0" style={{ transform: [{ translateX: offset }] }}>
        {there() && props.children()}
      </View>
    </Dialog>
  );
}

import { cleanup, signal, Text, untracked, View } from "nsh";
import type { JSX, MouseEvent, ViewProps, ViewRef } from "nsh";
import { Menu, MenuItem, Submenu } from "nsh/base";
import type { OpenChangeReason } from "nsh/base";
import { Icon } from "ely/ui";

/** How long the pointer may rest on its way to a submenu before the item under it opens instead. */
const REST = 300;
/** How long a submenu stays after the pointer left the menus, as NSH has it over a plain item. */
const CLOSE_DELAY = 300;
/** The least movement, in points, that tells a direction. */
const STRIDE = 6;

/** An item with the space around it, so that the pointer is on some item wherever it is in a menu. */
const ITEM = "group p-1";
const ROW = "h-10 flex-row items-center gap-3 px-3 rounded-lg group-hover:bg-muted group-focus:bg-muted";

interface Point {
  x: number;
  y: number;
}

/** A submenu's box in the window. */
interface Box extends Point {
  width: number;
  height: number;
}

/** Whether `at` lies in the triangle from `from` to the ends of the box's nearer edge. */
export function headsFor(from: Point, at: Point, box: Box) {
  const edge = from.x < box.x + box.width / 2 ? box.x : box.x + box.width;
  const along = (at.x - from.x) / (edge - from.x);
  if (!(along > 0 && along <= 1)) return false;
  const reach = (end: number) => from.y + (end - from.y) * along;
  return at.y >= reach(box.y) && at.y <= reach(box.y + box.height);
}

/** Which submenu is open: the pointer may cross other items on its way into it. */
export function safeTriangle() {
  const open = signal<string | null>(null);
  /** Where each submenu shown since the menu opened is. */
  const boxes = new Map<string, Box>();
  let last: Point | null = null;
  /** Where the pointer was a stride ago at least, or as the submenu opened, and the stride's end. */
  let apex: Point | null = null;
  let anchor: Point | null = null;
  let crossing = false;
  let movedAt = 0;
  let held: { key: string; change: () => void } | null = null;
  let resting: number | undefined;
  let leaving: number | undefined;

  const drop = () => {
    clearTimeout(resting);
    held = null;
  };
  const carryOut = () => {
    const due = held;
    drop();
    due?.change();
  };
  const hold = (next: { key: string; change: () => void }) => {
    drop();
    held = next;
    resting = setTimeout(carryOut, Math.max(0, movedAt + REST - Date.now()));
  };
  const show = (key: string | null) => {
    crossing = false;
    apex = anchor = last;
    open.set(key);
  };
  const stay = () => clearTimeout(leaving);
  cleanup(() => {
    drop();
    stay();
  });
  return {
    open,
    drop,
    /** The pointer came into the menu or a submenu. */
    enter: stay,
    /** The pointer left them; the submenu closes unless it comes back or the keyboard goes on. */
    leave() {
      stay();
      const left = untracked(open);
      leaving = setTimeout(() => untracked(open) === left && show(null), CLOSE_DELAY);
    },
    /** An item has the keyboard focus: what the pointer began elsewhere is off. `key` is the submenu it opens. */
    focus(key?: string) {
      stay();
      if (held && held.key !== key) drop();
    },
    reset() {
      drop();
      stay();
      boxes.clear();
      last = null;
      show(null);
    },
    move({ pagePosition: at }: MouseEvent) {
      movedAt = Date.now();
      last = at;
      if (!anchor) apex = anchor = at;
      else if (Math.hypot(at.x - anchor.x, at.y - anchor.y) >= STRIDE) [apex, anchor] = [anchor, at];
      const box = boxes.get(untracked(open) ?? "");
      crossing = apex !== null && box !== undefined && headsFor(apex, at, box);
      if (!held) return;
      if (crossing) hold(held);
      else carryOut();
    },
    async place(key: string, view: ViewRef) {
      const placed = await view.measure();
      if (placed) boxes.set(key, { ...placed.pagePosition, ...placed.bounds.size });
    },
    ask(key: string, next: boolean, reason: OpenChangeReason) {
      const change = () => {
        if (next) show(key);
        else if (untracked(open) === key) show(null);
      };
      if (reason === "hover" && crossing) return hold({ key, change });
      drop();
      stay();
      change();
    },
  };
}

export interface Choice {
  key: string;
  label: string;
}

export interface Options {
  key: string;
  label: string;
  value: string;
  /** They stay as they are while the menu is there. */
  choices: Choice[];
  /** How many things each choice shows. */
  counts?: number[];
  onChoose: (key: string) => void;
}

/** An item that shows a check while it is on. */
export function CheckItem(props: { label: string; checked: boolean; count?: number; role?: "menuitemradio"; class?: string; onFocusIn?: () => void; onSelect: () => void }) {
  return (
    <MenuItem class={`${ITEM} ${props.class ?? ""}`} role={props.role} checked={props.checked} accessibilityLabel={props.label} accessibilityDescription={props.count?.toString()} onFocusIn={props.onFocusIn} onSelect={props.onSelect}>
      <View class={ROW}>
        <View class={props.checked ? "" : "opacity-0"}>
          <Icon glyph="check" variant="accent" size="small" />
        </View>
        <Text class={props.checked ? "flex-1 text-sm font-semibold text-foreground truncate" : "flex-1 text-sm text-muted-foreground truncate"}>{props.label}</Text>
        {props.count !== undefined && <Text class="text-sm text-muted-foreground tabular-nums">{props.count}</Text>}
      </View>
    </MenuItem>
  );
}

export function ActionItem(props: { label: string; onSelect: () => void }) {
  return (
    <MenuItem class={ITEM} accessibilityLabel={props.label} onSelect={props.onSelect}>
      <View class={ROW}>
        <Text class="flex-1 text-sm text-foreground truncate">{props.label}</Text>
      </View>
    </MenuItem>
  );
}

/** A menu in the window's look. */
export function Dropdown(props: { trigger: JSX.Element; align?: "start" | "end"; onOpenChange?: (open: boolean) => void; children: JSX.Element } & Pick<ViewProps, "onMouseMove" | "onMouseEnter" | "onMouseLeave">) {
  return (
    <Menu
      placement="bottom"
      align={props.align}
      offset={6}
      popupClass="min-w-[216px] rounded-xl bg-popover border border-border transition duration-150 ease-out"
      popupStartingClass="opacity-0 -translate-y-1"
      popupEndingClass="opacity-0"
      trigger={props.trigger}
      onOpenChange={(e) => props.onOpenChange?.(e.open)}
    >
      <View onMouseMove={props.onMouseMove} onMouseEnter={props.onMouseEnter} onMouseLeave={props.onMouseLeave}>
        {props.children}
      </View>
    </Menu>
  );
}

/** A menu of settings, each with its choices in a submenu. */
export function OptionsMenu(props: { trigger: JSX.Element; options: Options[]; onOpenChange: (open: boolean) => void }) {
  const aim = safeTriangle();
  const keys = untracked(() => props.options.map((option) => option.key));
  const changed = (open: boolean) => {
    aim.reset();
    props.onOpenChange(open);
  };
  return (
    <Dropdown trigger={props.trigger} onOpenChange={changed} onMouseMove={aim.move} onMouseEnter={aim.enter} onMouseLeave={aim.leave}>
      {keys.map((key, i) => {
        const option = () => props.options[i];
        let list: ViewRef;
        return (
          <Submenu
            open={aim.open() === key}
            offset={0}
            onOpenChange={(e) => aim.ask(key, e.open, e.reason)}
            trigger={
              <MenuItem class={ITEM} accessibilityLabel={option().label} onFocusIn={() => aim.focus(key)} onMouseLeave={aim.drop}>
                <View class={`${ROW} ${aim.open() === key ? "bg-muted" : ""}`}>
                  <Text class="flex-1 text-sm text-foreground">{option().label}</Text>
                  <Text class="text-sm text-muted-foreground">{option().choices.find((choice) => choice.key === option().value)?.label}</Text>
                  <View testID={`${key}-arrow`} class="-rotate-90">
                    <Icon glyph="chevronDown" variant="muted" size="small" />
                  </View>
                </View>
              </MenuItem>
            }
          >
            <View ref={(view) => (list = view)} onLayout={() => aim.place(key, list)} onMouseEnter={aim.enter} onMouseLeave={aim.leave}>
              {untracked(() => option().choices).map((choice, at) => (
                <CheckItem role="menuitemradio" label={choice.label} checked={option().value === choice.key} count={option().counts?.[at]} onFocusIn={() => aim.focus()} onSelect={() => option().onChoose(choice.key)} />
              ))}
            </View>
          </Submenu>
        );
      })}
    </Dropdown>
  );
}

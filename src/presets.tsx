import { cleanup, computed, effect, List, Picker, signal, Text, untracked, View } from "nsh";
import type { MouseEvent, ViewRef } from "nsh";
import { pickSavePath } from "nsh/desktop";
import { Button, Dialog, Icon, IconButton, TextField } from "ely/ui";
import { copy } from "./copy";
import { signed } from "./format";
import { ActionItem, Dropdown, OptionsMenu } from "./menu";
import { Search } from "./search";
import { clear, command, message, opened, preview, reject, setPresetList } from "./session";
import type { Listed, PresetList, Status } from "./session";
import { deleting } from "./window";

const LARGEST = 4 * 1024 * 1024;
const REVEALED = "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100";

/** What the user set up for the new preset; it outlives a visit to the library, not the preset. */
const naming = signal("");
export const advanced = signal(false);

export function endNaming() {
  naming.set("");
  advanced.set(false);
}

const start = (from: "flat" | "copy") => command(`new-${opened()}`, { cmd: "new", from });
const act = (cmd: "select" | "revert" | "delete", { name, file, catalog_id }: Listed) => command(`${cmd}-${file ?? name}`, { cmd, name, file, catalog_id });
/** Acts on the open preset, or not at all once another is open. */
const actOnOpen = (cmd: "save" | "revert", name?: string) => command(`${cmd}-${opened()}`, { cmd, name, opened: opened() });

type Row = { key: string; title: string } | { key: string; preset: Listed };

function rowsOf({ library: installed, preset_list }: Status, query: string): Row[] {
  const wanted = query.trim().toLowerCase();
  const library = preset_list.shown.flatMap((index) => installed.find((preset) => preset.index === index) ?? []);
  return (["saved", "autoeq"] as const).flatMap((group) => {
    const found = library.filter((preset) => preset.group_key === group && [preset.name, copy[group]].some((text) => text.toLowerCase().includes(wanted)));
    return found.length ? [{ key: group, title: copy[group] }, ...found.map((preset) => ({ key: preset.file ?? preset.name, preset }))] : [];
  });
}

const FILTERS: { key: PresetList["filter"]; label: string }[] = [
  { key: "all", label: copy.showAll },
  { key: "in-use", label: copy.showInUse },
  { key: "mine", label: copy.showMine },
  { key: "autoeq", label: copy.showAutoeq },
];
const SORTS: { key: PresetList["sort"]; label: string }[] = [
  { key: "library", label: copy.sortLibrary },
  { key: "name", label: copy.sortName },
  { key: "preamp", label: copy.sortPreamp },
];
const ROWS = [
  { key: "compact", label: copy.rowsCompact },
  { key: "detailed", label: copy.rowsDetailed },
];

function ListOptions(props: { list: Status["preset_list"] }) {
  const open = signal(false);
  return (
    <View class={open() ? "" : REVEALED}>
      <OptionsMenu
        onOpenChange={(now) => open.set(now)}
        options={[
          { key: "show", label: copy.listShow, value: props.list.filter, choices: FILTERS, counts: props.list.counts, onChoose: (filter) => setPresetList({ filter: filter as PresetList["filter"] }) },
          { key: "sort", label: copy.listSort, value: props.list.sort, choices: SORTS, onChoose: (sort) => setPresetList({ sort: sort as PresetList["sort"] }) },
          { key: "rows", label: copy.listRows, value: props.list.compact ? "compact" : "detailed", choices: ROWS, onChoose: (rows) => setPresetList({ compact: rows === "compact" }) },
        ]}
        trigger={
          <View role="button" accessibilityLabel={copy.listOptions} class="w-8 h-8 items-center justify-center rounded-lg hover:bg-muted focus-visible:bg-muted">
            <Icon glyph="more" size="small" />
          </View>
        }
      />
    </View>
  );
}

function PresetRow(props: { preset: Listed; compact: boolean; onOpen: () => void; onDelete: () => void }) {
  const saved = () => props.preset.group_key === "saved";
  const height = () => (props.compact ? "h-12" : "h-16");
  const decibels = () => `${signed(props.preset.preamp)} dB`;
  const preamp = () => copy.rowPreamp(decibels());
  return (
    <View class={`group ${height()} flex-row items-center gap-3`}>
      <View
        class={`flex-1 ${height()} flex-row items-center gap-3 group-hover:pr-20 group-focus-within:pr-20`}
        role="button"
        accessibilityDescription={preamp()}
        accessibilityLabel={props.preset.modified ? copy.edited(props.preset.name) : props.preset.name}
        onPress={() => {
          act("select", props.preset);
          preview(null);
          props.onOpen();
        }}
      >
        <View class="shrink gap-1">
          <Text class={props.preset.active ? "text-base font-semibold text-foreground truncate" : "text-base text-muted-foreground group-hover:text-foreground truncate"}>{props.preset.name}</Text>
          {!props.compact && <Text class="text-xs text-muted-foreground tabular-nums">{preamp()}</Text>}
        </View>
        {props.preset.modified && <Icon glyph="edit" variant="accent" size="small" />}
        {props.compact && <Text class="ml-auto shrink-0 text-xs text-muted-foreground tabular-nums group-hover:hidden group-focus-within:hidden">{decibels()}</Text>}
      </View>
      <View class={`absolute right-0 ${height()} flex-row items-center gap-2 ${REVEALED}`}>
        {props.preset.modified && <IconButton glyph="undo" label={copy.revertNamed(props.preset.name)} variant="quiet" size="small" onPress={() => act("revert", props.preset)} />}
        <IconButton
          glyph={saved() ? "trash" : "minus"}
          label={(saved() ? copy.deleteNamed : copy.removeNamed)(props.preset.name)}
          variant="quiet"
          size="small"
          onPress={() => (saved() ? props.onDelete() : command(`uninstall-${props.preset.name}`, { cmd: "uninstall", name: props.preset.name }))}
        />
      </View>
    </View>
  );
}

/** Asks before a saved preset's file goes. */
export function DeleteDialog() {
  const close = () => deleting.set(null);
  const remove = () => {
    act("delete", untracked(deleting)!);
    close();
  };
  return (
    <Dialog open={deleting() !== null} title={copy.deleteTitle(deleting()?.name ?? "")} variant="destructive" backdrop="dim" onClose={close}>
      <View class="py-3 gap-9">
        <Text class="text-base text-muted-foreground">{copy.deleteBody}</Text>
        <View class="flex-row justify-end gap-3">
          <Button label={copy.cancel} variant="outline" onPress={close} />
          <Button label={copy.delete} variant="accent" onPress={remove} />
        </View>
      </View>
    </Dialog>
  );
}

/** The user's presets, and the way to more of them. */
export function Sidebar(props: { status: Status; drawn: boolean; onBrowse: () => void; onSettings: () => void; onOpen: () => void; onHide: () => void }) {
  const query = signal("");
  /** Rows stay as they are, under the pointer too, until one of them changes. */
  const rows = computed(() => JSON.stringify(rowsOf(props.status, query())));
  /** The row under the pointer, by its key: the row may be drawn anew there. */
  const pointed = signal<string | null>(null);
  const leave = (key: string) => {
    if (untracked(pointed) === key) pointed.set(null);
  };
  /** The rows drawn, and where the pointer is among them. */
  const cells = new Map<ViewRef, () => string>();
  let pointer: MouseEvent["pagePosition"] | null = null;
  /** Takes the row that scrolled under the pointer: a pointer that rests hears nothing of it. */
  const scrolled = async () => {
    const at = pointer;
    if (!at) return;
    const boxes = await Promise.all([...cells].map(async ([view, key]) => ({ key, box: await view.measure() })));
    if (at !== pointer) return;
    const under = boxes.find(({ box }) => box && at.y >= box.pagePosition.y && at.y < box.pagePosition.y + box.bounds.size.height);
    pointed.set(under ? untracked(under.key) : null);
  };
  /** The pointer left the list, whichever row it was last seen on. */
  const left = () => {
    pointer = null;
    pointed.set(null);
  };
  const audition = computed(() => {
    const row = (JSON.parse(rows()) as Row[]).find((row) => row.key === pointed());
    return row && "preset" in row && !row.preset.active ? JSON.stringify(row.preset) : null;
  });
  effect(() => {
    const preset = audition();
    queueMicrotask(() => void preview(preset === null ? null : JSON.parse(preset)));
  });
  cleanup(() => void preview(null));
  const create = () => {
    props.onOpen();
    if (!untracked(() => props.status.creating)) start("flat");
  };
  return (
    <View class="w-72 h-full p-9 gap-6 bg-card">
      <View class="group h-8 flex-row items-center gap-1">
        <Text class="flex-1 text-lg font-semibold text-foreground">{copy.presets}</Text>
        <ListOptions list={props.status.preset_list} />
        <View class={props.drawn ? "" : REVEALED}>
          <IconButton glyph={props.drawn ? "close" : "menu"} label={props.drawn ? copy.closeSidebar : copy.hideSidebar} variant="quiet" size="small" onPress={props.onHide} />
        </View>
      </View>
      <Search label={copy.searchPresets} value={query()} onChange={(wanted) => query.set(wanted)} />
      <View class="flex-1" onMouseMove={(e) => (pointer = e.pagePosition)} onMouseLeave={left}>
        <List
          class="flex-1"
          onScroll={() => void scrolled()}
          each={JSON.parse(rows()) as Row[]}
          keyExtractor={(row) => row.key}
          empty={<Text class="text-sm text-muted-foreground">{query() === "" ? copy.presetsEmpty : copy.noMatches}</Text>}
        >
          {(row) => {
            const key = computed(() => row().key);
            const shown = computed(() => JSON.stringify(row()));
            // The list draws other rows in the same place as it scrolls.
            effect(() => {
              const was = key();
              cleanup(() => queueMicrotask(() => leave(was)));
            });
            const point = () => pointed.set(untracked(key));
            const drawn = (view: ViewRef) => {
              cells.set(view, key);
              cleanup(() => cells.delete(view));
            };
            return (
              <View ref={drawn} onMouseEnter={point} onMouseMove={point} onMouseLeave={() => leave(untracked(key))}>
                {[JSON.parse(shown()) as Row].map((now) =>
                  "title" in now ? (
                    <Text class="pt-6 pb-3 text-xs text-muted-foreground">{now.title}</Text>
                  ) : (
                    <PresetRow preset={now.preset} compact={props.status.preset_list.compact} onOpen={props.onOpen} onDelete={() => deleting.set(now.preset)} />
                  ),
                )}
              </View>
            );
          }}
        </List>
      </View>
      <View class="gap-3">
        <Button label={copy.newPreset} variant="primary" onPress={create} />
        <Button label={copy.library} variant="quiet" onPress={props.onBrowse} />
        <Button label={copy.settings} variant="quiet" onPress={props.onSettings} />
      </View>
    </View>
  );
}

const filters = (extensions: string[]) => [{ name: copy.fileType, extensions }];
const unopened = (key: string, error: unknown) => reject(key, copy.pickerFailed(message(error)));

async function exportFile(name: string) {
  const target = opened();
  const key = `export-${target}`;
  clear(key);
  try {
    const path = await pickSavePath({ fileName: `${name}.json`, filters: filters(["json"]) });
    if (path !== null) await command(key, { cmd: "export", path, opened: target });
  } catch (error) {
    unopened(key, error);
  }
}

async function pickText(key: string) {
  clear(key);
  const [picked] = await Picker.pickFiles({ maxSize: LARGEST, filters: filters(["json", "txt"]) });
  if (!picked) return null;
  if (!picked.file) {
    reject(key, copy.fileTooLarge(picked.name));
    return null;
  }
  const bytes = await picked.file.arrayBuffer();
  try {
    return { file: picked.name, text: new TextDecoder("utf-8", { fatal: true }).decode(bytes) };
  } catch {
    reject(key, copy.notText(picked.name));
    return null;
  }
}

/** What can be done with the open preset: its edits first, the rest under the pointer. */
export function PresetActions(props: { status: Status; narrow: boolean }) {
  const saved = () => props.status.library.some((preset) => preset.active && preset.group_key === "saved");
  const saveCopy = () => command(`copy-${opened()}`, { cmd: "new", from: "copy", opened: opened() });
  const exportOpen = () => exportFile(untracked(() => props.status.preset.name));
  return (
    <View>
      {props.narrow ? (
        <View class="h-12 flex-row items-center gap-3">
          {props.status.preset.modified && saved() && <Button label={copy.saveChanges} variant="accent" size="small" onPress={() => actOnOpen("save")} />}
          <Dropdown
            align="end"
            trigger={
              <View role="button" accessibilityLabel={copy.presetOptions} class="w-8 h-8 items-center justify-center rounded-lg hover:bg-muted focus-visible:bg-muted">
                <Icon glyph="more" size="small" />
              </View>
            }
          >
            {props.status.preset.modified && <ActionItem label={copy.revert} onSelect={() => actOnOpen("revert")} />}
            <ActionItem label={copy.saveCopy} onSelect={saveCopy} />
            <ActionItem label={copy.exportFile} onSelect={exportOpen} />
          </Dropdown>
        </View>
      ) : (
        <View class="h-8 flex-row items-center gap-6">
          {props.status.preset.modified && saved() && <Button label={copy.saveChanges} variant="accent" size="small" onPress={() => actOnOpen("save")} />}
          {props.status.preset.modified && <Button label={copy.revert} variant="link" size="small" onPress={() => actOnOpen("revert")} />}
          <View class={`flex-row gap-6 ${REVEALED}`}>
            <Button label={copy.saveCopy} variant="link" size="small" onPress={saveCopy} />
            <Button label={copy.exportFile} variant="link" size="small" onPress={exportOpen} />
          </View>
        </View>
      )}
    </View>
  );
}

/** Names a new preset, chooses what it starts from, and saves it. */
export function Naming() {
  const save = () => actOnOpen("save", untracked(naming));
  const importFile = async () => {
    const key = `import-${opened()}`;
    const picked = await pickText(key).catch((error) => unopened(key, error));
    const imported = picked && (await command(key, { cmd: "import", ...picked }));
    if (imported) naming.set(imported.preset.name);
  };
  return (
    <View class="flex-1 gap-2">
      <View class="flex-row items-end gap-3">
        <View class="flex-1">
          <TextField label={copy.presetName} value={naming()} onChange={(e) => naming.set(e.value)} onSubmit={save} />
        </View>
        <Button label={copy.advanced} variant={advanced() ? "primary" : "outline"} size="small" onPress={() => advanced.set(!untracked(advanced))} />
      </View>
      <View class="min-h-8 flex-row flex-wrap items-center gap-3">
        <Button label={copy.save} variant="accent" size="small" onPress={save} />
        <Button label={copy.cancel} variant="link" size="small" onPress={() => command(`new-${opened()}`, { cmd: "cancel-new", opened: opened() })} />
        <Button label={copy.startFlat} variant="link" size="small" onPress={() => start("flat")} />
        <Button label={copy.startCopy} variant="link" size="small" onPress={() => start("copy")} />
        <Button label={copy.importFile} variant="link" size="small" onPress={importFile} />
      </View>
    </View>
  );
}

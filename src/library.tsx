import { computed, List, signal, Text, untracked, View } from "nsh";
import { Button, SearchField } from "ely/ui";
import { Catalog } from "refect-native";
import { copy } from "./copy";
import { DeleteDialog } from "./presets";
import { clear, command, download, message, reject } from "./session";
import type { Listed, Status } from "./session";

const CATALOG = "catalog";
const PAGE = 100;

interface Offer {
  name: string;
  installed: boolean;
  /** The saved copy of a community preset. */
  saved?: Listed;
  /** The catalog's id; bundled presets have none. */
  id?: string;
}

type Row = { key: string; title: string; count?: string } | { key: string; offer: Offer };

type Found = { total: number; profiles: { id: string; name: string; creator: string; details: string }[] };

const loading = signal(false);
/** How often the community catalog was read; 0 before the first time. */
const loads = signal(0);
const failed = signal(false);
const busy = signal<string[]>([]);

async function load() {
  if (untracked(loading)) return;
  clear(CATALOG);
  loading.set(true);
  failed.set(false);
  try {
    const warning = await Catalog.load();
    if (warning) reject(CATALOG, warning);
    loads.set(untracked(loads) + 1);
  } catch (error) {
    failed.set(true);
    reject(CATALOG, message(error));
  }
  loading.set(false);
}

async function install({ name, id }: Offer) {
  const key = id ?? name;
  if (untracked(busy).includes(key)) return;
  busy.set([...untracked(busy), key]);
  await (id === undefined ? command(`install-${name}`, { cmd: "install", name }) : download(id));
  busy.set(untracked(busy).filter((other) => other !== key));
}

function OfferRow(props: { offer: Offer; onDelete: (preset: Listed) => void }) {
  const installing = () => busy().includes(props.offer.id ?? props.offer.name);
  const change = () => {
    const { offer } = props;
    if (!offer.installed) install(offer);
    else if (offer.saved) props.onDelete(offer.saved);
    else command(`uninstall-${offer.name}`, { cmd: "uninstall", name: offer.name });
  };
  return (
    <View class="group h-14 flex-row items-center gap-6">
      <Text class={`flex-1 text-base truncate ${props.offer.installed ? "font-semibold text-foreground" : "text-muted-foreground group-hover:text-foreground"}`}>{props.offer.name}</Text>
      <View class={installing() ? "" : "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100"}>
        <Button
          label={installing() ? copy.installing : props.offer.installed ? copy.remove : copy.install}
          accessibilityLabel={(props.offer.installed ? copy.removeNamed : copy.installNamed)(props.offer.name)}
          variant="link"
          size="small"
          disabled={installing()}
          onPress={change}
        />
      </View>
    </View>
  );
}

/** Every preset there is to install: the bundled ones, then the community's. */
export function Library(props: { status: Status; onBack: () => void }) {
  const query = signal("");
  const limit = signal(PAGE);
  const leaving = signal<Listed | null>(null);
  const bundled = Catalog.bundled();
  if (untracked(loads) === 0) load();

  const found = computed<Found>(() => (loads() === 0 ? { total: 0, profiles: [] } : JSON.parse(Catalog.search(query(), limit()))));
  const rows = computed<Row[]>(() => {
    const installed = new Set(props.status.library.filter((preset) => preset.group_key === "autoeq").map((preset) => preset.name));
    // Of files copied by hand, the first listed counts as the installed one.
    const saved = new Map([...props.status.library].reverse().map((preset) => [preset.catalog_id, preset]));
    const wanted = query().trim().toLowerCase();
    const own = bundled.filter((name) => name.toLowerCase().includes(wanted)).map((name) => ({ key: name, offer: { name, installed: installed.has(name) } }));
    const others = found().profiles.map(({ id, name }) => ({ key: id, offer: { id, name, installed: saved.has(id), saved: saved.get(id) } }));
    return [
      ...(own.length ? [{ key: "bundled", title: copy.bundled, count: copy.installedCount(installed.size) }, ...own] : []),
      ...(others.length ? [{ key: "community", title: copy.community }, ...others] : []),
    ];
  });
  const search = (text: string) => {
    query.set(text);
    limit.set(PAGE);
  };
  const more = computed(() => limit() < found().total);
  return (
    <View class="flex-1 gap-9">
      <View class="flex-row items-center gap-9">
        <Text class="flex-1 text-4xl leading-[48px] font-bold text-foreground">{copy.library}</Text>
        <Button label={copy.back} variant="quiet" onPress={props.onBack} />
      </View>
      <SearchField label={copy.searchLibrary} placeholder={copy.searchLibrary} clear={copy.clearSearch} variant="quiet" size="large" onChange={(e) => search(e.value)} onClear={() => search("")} />
      <View class="flex-1">
        <List
          class="flex-1"
          each={rows()}
          keyExtractor={(row) => row.key}
          empty={<Text class="text-sm text-muted-foreground">{loading() ? "" : copy.noMatches}</Text>}
          footer={
            <View class="py-6 items-start">
              {loading() && <Text class="text-sm text-muted-foreground">{copy.catalogLoading}</Text>}
              {more() && <Button label={copy.loadMore} variant="outline" size="small" onPress={() => limit.set(untracked(limit) + PAGE)} />}
              {failed() && <Button label={copy.retry} variant="outline" size="small" onPress={load} />}
            </View>
          }
        >
          {(row) => {
            const shown = computed(() => row());
            return (
              <View>
                {[shown()].map((now) =>
                  "title" in now ? (
                    <View class="pt-6 pb-3 flex-row gap-3">
                      <Text class="text-sm text-muted-foreground">{now.title}</Text>
                      {now.count && <Text class="text-sm text-muted-foreground tabular-nums">{now.count}</Text>}
                    </View>
                  ) : (
                    <OfferRow offer={now.offer} onDelete={(preset) => leaving.set(preset)} />
                  ),
                )}
              </View>
            );
          }}
        </List>
        <DeleteDialog preset={leaving()} onClose={() => leaving.set(null)} />
      </View>
    </View>
  );
}

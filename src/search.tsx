import { cleanup, computed, effect, keymap, signal, View } from "nsh";
import type { InputRef } from "nsh";
import { Input } from "nsh/base";
import { Icon, IconButton } from "ely/ui";
import { copy } from "./copy";

/** ELY's quiet SearchField, except that a press anywhere on the row focuses the text. */
export function Search(props: { label: string; value: string; large?: boolean; onChange: (query: string) => void }) {
  let input: InputRef | undefined;
  const clear = () => {
    props.onChange("");
    input?.focus();
  };
  const focused = signal(false);
  const clearable = computed(() => focused() && props.value !== "");
  effect(() => {
    if (clearable()) cleanup(keymap.bind("escape", clear, { when: "always" }));
  });
  return (
    <View
      class={`${props.large ? "h-10" : "h-8"} shrink-0 flex-row items-center gap-2 px-3 border-b border-border focus-within:border-ring bg-popover`}
      testID="search"
      role="search"
      focusable={false}
      onPress={() => input?.focus()}
      onFocusIn={() => focused.set(true)}
      onFocusOut={() => focused.set(false)}
    >
      <Icon glyph="search" variant="muted" size="small" />
      <Input
        ref={(node: InputRef) => (input = node)}
        class="flex-1 min-w-0 h-full font-mono text-sm text-card-foreground placeholder:text-muted-foreground caret-ring"
        accessibilityLabel={props.label}
        placeholder={props.label}
        value={props.value}
        returnKeyType="search"
        autoCapitalize="none"
        autoCorrect={false}
        onChange={(e) => props.onChange(e.value)}
      />
      {props.value !== "" && <IconButton glyph="close" label={copy.clearSearch} variant="quiet" size="small" onPress={clear} />}
    </View>
  );
}

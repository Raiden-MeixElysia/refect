import { mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { EqualizerScreen } from "./src/equalizer";

mount(() => (
  <Window id="main">
    <View class="flex-1 bg-background text-foreground">
      <EqualizerScreen />
    </View>
  </Window>
));

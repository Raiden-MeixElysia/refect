pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Effects
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui

// Refect in the Omarchy bar. The popup is drawn in Body.qml; this file keeps
// the CLI connection and owns the bar mark and panel.
Panel {
  id: root
  moduleName: "othmane.refect"
  ipcTarget: "othmane.refect"
  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  Commons.Translations { id: strings; directory: Qt.resolvedUrl("i18n") }

  property bool busy: false
  property bool loaded: false
  property bool pendingRefresh: false
  property string errorText: ""
  property var status: null

  // "size" scales the popup in percent. The card is 352 shell units wide,
  // while Body lays out against 384 of its own units: a slightly bigger card
  // with slightly smaller text and controls inside.
  readonly property real unit: Style.effectiveSpacingScale
    * Math.max(80, Math.min(140, Number(setting("size", 108)) || 108)) / 100
  readonly property real panelWidth: 352
  readonly property real bodyWidth: 384

  // Palette, corner radius, font and dither tone resolved by the running app.
  readonly property var appearance: status && status.appearance ? status.appearance : null
  readonly property var preset: status && status.preset ? status.preset : null
  readonly property var outputs: status && Array.isArray(status.outputs) ? status.outputs : []
  readonly property bool bypassed: status ? status.bypass === true : false
  readonly property bool autoPreamp: status ? status.auto_preamp === true : false
  readonly property bool autoOutput: status ? status.auto_output !== false : true
  readonly property var autoload: status && status.autoload ? status.autoload : ({})
  readonly property string selectedOutput: status && status.output ? String(status.output) : ""
  readonly property string linkedPreset: selectedOutput && autoload[selectedOutput]
    ? String(autoload[selectedOutput]) : ""

  function refresh() {
    if (ctlProc.running) {
      pendingRefresh = true
      return
    }
    run(["status"], true)
  }

  // A settings or theme write arrived; read status again as soon as the CLI is free.
  function requestRefresh() {
    refresh()
  }

  function run(args, isRefresh) {
    if (ctlProc.running) {
      if (isRefresh === true) pendingRefresh = true
      return
    }
    ctlProc.refreshing = isRefresh === true
    if (ctlProc.refreshing) pendingRefresh = false
    if (!ctlProc.refreshing) busy = true
    ctlProc.command = ["refect-cli", "--json"].concat(args)
    ctlProc.running = true
  }

  function accept(text, isRefresh) {
    var envelope = null
    try {
      envelope = JSON.parse((text || "").trim())
    } catch (e) {
      envelope = null
    }
    if (envelope && envelope.ok === true && envelope.data) {
      status = envelope.data
      errorText = ""
      loaded = true
      return
    }
    if (!isRefresh) {
      errorText = envelope && envelope.error ? String(envelope.error) : strings.t("error.unknown")
    } else if (!loaded) {
      errorText = strings.t("offline")
      status = null
    }
  }

  function act(action, value) {
    if (!action || busy) return
    if (action === "refresh") { refresh(); return }
    if (action === "open") { run(["open"]); root.close(); return }
    if (!status) return
    if (action === "bypass") run(["bypass", bypassed ? "off" : "on"])
    else if (action === "auto-preamp") run(["auto-preamp", autoPreamp ? "off" : "on"])
    else if (action === "auto-output") run(["output", "auto", autoOutput ? "off" : "on"])
    else if (action === "output-next") run(["output", "next"])
    else if (action === "output") run(["output", String(value)])
    else if (action === "preset") run(["preset", String(value)])
    else if (action === "autoload") {
      var name = preset && preset.name ? String(preset.name) : ""
      if (!name) return
      if (linkedPreset && linkedPreset === name) run(["autoload", "off"])
      else run(["autoload", name])
    }
  }

  function refreshTooltip() {
    if (!status || !preset) return strings.t("tooltip")
    return strings.t("tooltip.preset")
      .arg(preset.name)
      .arg(bypassed ? strings.t("tooltip.bypass") : "")
  }

  Component.onCompleted: refresh()
  onOpenedChanged: if (opened) refresh()

  Timer {
    interval: 1500
    running: root.opened
    repeat: true
    onTriggered: root.refresh()
  }

  // Appearance changes are pushed as soon as the app saves settings or Omarchy
  // swaps the theme, instead of waiting for the next poll.
  FileView {
    id: settingsWatch
    path: Quickshell.env("HOME") + "/.config/refect/settings.json"
    watchChanges: true
    preload: false
    printErrors: false
    onFileChanged: {
      reload()
      root.requestRefresh()
    }
  }
  FileView {
    id: themeWatch
    path: Quickshell.env("HOME") + "/.local/state/omarchy/current/theme/colors.toml"
    watchChanges: true
    preload: false
    printErrors: false
    onFileChanged: {
      reload()
      root.requestRefresh()
    }
  }

  Process {
    id: ctlProc
    property bool refreshing: false
    command: []
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: root.accept(text, ctlProc.refreshing)
    }
    onExited: function(code) {
      if (code !== 0 && ctlProc.refreshing && !root.loaded) {
        root.errorText = root.errorText || strings.t("offline")
      }
      ctlProc.refreshing = false
      root.busy = false
      if (root.pendingRefresh && root.opened) {
        root.pendingRefresh = false
        Qt.callLater(root.refresh)
      }
    }
  }

  // The bar button: four faders, the same mark as the app icon.
  BarIconButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    tooltipText: root.refreshTooltip()
    onPressed: function(b) {
      if (b === Qt.LeftButton) root.toggle()
      else { root.close(); root.refresh() }
    }
    iconComponent: Component {
      Item {
        anchors.fill: parent
        Mark {
          anchors.centerIn: parent
          height: Style.space(15)
          width: height * 21 / 19
          color: root.bypassed && root.status ? Commons.Color.urgent : root.barForeground
        }
      }
    }
  }

  KeyboardPanel {
    id: panel
    anchorItem: button
    owner: root
    bar: root.bar
    open: root.opened
    padding: 0
    focusTarget: panel.loadedContent
    readonly property real sides: Border.left(borderSpec) + Border.right(borderSpec)
    readonly property real inner: Math.max(0, Style.cornerRadius - Math.max(Border.left(borderSpec), Border.top(borderSpec)))
    contentWidth: panel.fittedContentWidth(Math.round(root.panelWidth * root.unit) + sides)
    contentHeight: panel.fittedContentHeight(panel.loadedContent
      ? panel.loadedContent.implicitHeight
      : Math.round(600 * root.unit))

    content: Body {
      id: body
      anchors.fill: parent
      u: Math.max(0.4, width / root.bodyWidth)
      strings: strings
      status: root.status
      appearance: root.appearance
      errorText: root.errorText
      busy: root.busy
      onAct: function(action, value) { root.act(action, value) }
      onDismissed: root.close()
      layer.enabled: panel.inner > 0
      layer.effect: MultiEffect { maskEnabled: true; maskSource: corners }
      Rectangle { id: corners; anchors.fill: parent; radius: panel.inner; visible: false; layer.enabled: panel.inner > 0 }
    }
  }
}

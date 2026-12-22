import QtQuick
import QtQuick.Effects
import QtQuick.Shapes

// Refect's bar panel, drawn in the compact style of Omarchy's Local AI panel
// with an ordered-dither gradient behind the header instead of a picture.
// Colours, corner softness, typography and dither tone follow the running
// app's resolved appearance; the Local AI palette is the offline fallback.
// Every length is in Refect panel units, times `u`. The card is laid out at
// 384 units wide, while BarWidget gives it 352 shell units, so the popup is
// roomier without scaling its text and controls up.
FocusScope {
  id: body
  focus: true

  property QtObject strings: null
  property var status: null
  property var appearance: null
  property string errorText: ""
  property bool busy: false
  property real u: 1.1
  property string fallbackFont: "sans-serif"
  property bool reduceMotion: false
  property real reveal: 0
  Behavior on reveal {
    NumberAnimation { duration: body.reduceMotion ? 0 : 220; easing.type: Easing.OutCubic }
  }
  readonly property real pad: 16 * u
  readonly property real hair: Math.max(1, Math.round(u))
  readonly property real presetRowH: (44 + Math.max(0, textScale - 1) * 28) * u
  readonly property real outputRowH: 38 * u
  readonly property real visiblePresetRows: 5
  readonly property real visibleOutputRows: 3

  readonly property var fallbackColors: ({
    bg: "#161616", page: "#111112", panel: "#1c1c1c", panel_hi: "#262524",
    text: "#eceae6", muted: "#aaa7a1", faint: "#777570",
    accent: "#f2efe9", ink: "#12120f", accent_text: "#12120f",
    switch_on: "#f2efe9", on_knob: "#12120f",
    border: "#353432", border_soft: "#2a2928",
    hover: "#242322", press: "#2c2b2a",
    track: "#3a3937", knob: "#d6d3cd",
    fill_neutral: "#454340", ok: "#8fbf7f", warn: "#e0a35a", err: "#dc143c",
    grid: "#2a2928", dither: "#39342e", wash: "#5d4f3d"
  })
  readonly property var look: appearance && appearance.colors
    ? appearance
    : (status && status.appearance && status.appearance.colors ? status.appearance : null)

  function col(key) {
    var c = body.look && body.look.colors ? body.look.colors : null
    if (c && c[key] !== undefined && c[key] !== null && String(c[key]) !== "") return c[key]
    return body.fallbackColors[key] || body.fallbackColors.text
  }
  function rr(v) {
    return Math.max(1, v * body.corner * body.u)
  }
  function rgbaString(c, a) {
    return "rgba(" + Math.round(c.r * 255) + "," + Math.round(c.g * 255) + "," + Math.round(c.b * 255) + "," + a + ")"
  }

  readonly property color cBg: col("page")
  readonly property color cSurface: col("panel")
  readonly property color cSurfaceHi: col("panel_hi")
  readonly property color cText: col("text")
  readonly property color cAccent: col("accent")
  readonly property color cRed: col("err")
  readonly property color cMuted: col("muted")
  readonly property color cFaint: col("faint")
  readonly property color cLine: col("border")
  readonly property color cLineSoft: col("border_soft")
  readonly property color cHover: col("hover")
  readonly property color cPress: col("press")
  readonly property color cTrack: col("track")
  readonly property color cKnob: col("knob")
  readonly property color cSwitchOn: col("switch_on")
  readonly property color cOnKnob: col("on_knob")
  readonly property color cInk: col("ink")
  readonly property color cDither: col("dither")
  readonly property color cWash: col("wash")
  readonly property real corner: look ? Math.max(0.2, Number(look.corner_factor) || 1) : 1
  readonly property real textScale: look ? Math.max(0.8, Math.min(1.3, Number(look.text_scale) || 1)) : 1
  readonly property string appFont: look ? String(look.font || "") : ""

  readonly property var preset: status && status.preset ? status.preset : null
  // The preset list is kept as the same model array while its names/groups are
  // unchanged, so status refreshes and toggles never reset the ListView's scroll.
  property var library: []
  property string librarySignature: ""
  readonly property var outputs: status && Array.isArray(status.outputs) ? status.outputs : []
  readonly property bool bypassed: status ? status.bypass === true : false
  readonly property bool autoOutput: status ? status.auto_output !== false : true
  readonly property var autoload: status && status.autoload ? status.autoload : ({})
  readonly property string selectedOutput: status && status.output ? String(status.output) : ""
  readonly property string linkedPreset: selectedOutput && autoload[selectedOutput] ? String(autoload[selectedOutput]) : ""
  readonly property bool online: !!status
  readonly property bool interactive: online && !busy
  readonly property bool canLink: interactive && !!preset
  function syncLibrary() {
    var next = []
    if (body.status && Array.isArray(body.status.library)) {
      for (var i = 0; i < body.status.library.length; i++) {
        var e = body.status.library[i]
        if (e && e.name) next.push(e)
      }
    }
    var sig = JSON.stringify(next.map(function(e) {
      return [String(e.name || ""), String(e.group || ""), e.modified === true]
    }))
    if (sig === body.librarySignature) return
    body.librarySignature = sig
    body.library = next
  }
  onStatusChanged: syncLibrary()
  Component.onCompleted: {
    syncLibrary()
    reveal = 1
  }
  readonly property int activePresetIndex: {
    if (!preset) return -1
    for (var i = 0; i < library.length; i++) {
      var e = library[i]
      if (e && e.name === preset.name && String(e.group || "") === String(preset.group || "")) return i
    }
    return -1
  }
  readonly property string subtitle: {
    if (!preset) return errorText ? errorText : body.t("loading", "Reading audio state…")
    var group = preset.group ? String(preset.group) : ""
    var state = bypassed ? body.t("status.bypassed", "Bypassed") : body.t("status.on", "On")
    return group ? group + " · " + state : state
  }
  // True when the open preset is the one autoloaded for the selected output.
  readonly property bool autoloadOn: !!preset && linkedPreset !== ""
    && linkedPreset === String(preset.name)

  signal act(string action, string value)
  signal dismissed()

  function t(key, fallback) {
    if (body.strings && typeof body.strings.t === "function") {
      var v = body.strings.t(key)
      if (v !== key && v !== undefined && v !== null) return String(v)
    }
    return fallback !== undefined ? fallback : key
  }

  implicitWidth: Math.round(384 * u)
  implicitHeight: Math.round(Math.max(480 * u, column.height + 118 * u))

  FontLoader { id: hanken; source: Qt.resolvedUrl("fonts/hanken.woff2") }
  readonly property string fontFamily: {
    if (body.appFont === "poppins") return "Poppins"
    if (body.appFont === "noto") return "Noto Sans"
    if (body.appFont === "mono") return "monospace"
    return hanken.name.length > 0 ? hanken.name : fallbackFont
  }

  Keys.onPressed: function(e) {
    if (e.key === Qt.Key_Escape) {
      body.dismissed()
      e.accepted = true
    }
  }

  // ---------------------------------------------------------------- pieces

  component T: Text {
    property real px: 13
    property int w: 400
    property bool num: false
    property real lh: 0
    color: body.cText
    textFormat: Text.PlainText
    font.family: body.fontFamily
    font.pixelSize: px * body.u * body.textScale
    font.variableAxes: ({ wght: w })
    font.features: num ? ({ tnum: 1 }) : ({})
    lineHeight: lh > 0 ? lh / 1.303 : 1
    elide: Text.ElideRight
    Behavior on color { ColorAnimation { duration: body.reduceMotion ? 0 : 150 } }
  }

  component Icon: Item {
    id: icon
    property string name: ""
    property real size: 16
    property color color: body.cMuted
    readonly property var paths: ({
      power: "M12 4v8M7.05 6.05a7 7 0 1 0 9.9 0",
      refresh: "M20 11a8 8 0 0 0-14.9-3M4 4v4h4M4 13a8 8 0 0 0 14.9 3M20 20v-4h-4",
      grow: "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5",
      check: "M5 12.5l4.5 4.5L19 7.5",
      next: "M9 6l6 6-6 6",
      pencil: "M4 20h4L18.5 9.5a2.1 2.1 0 0 0-3-3L5 17v3zM14 7l3 3",
      revert: "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5"
    })
    width: size * body.u
    height: size * body.u
    Shape {
      width: 24; height: 24
      scale: icon.width / 24
      transformOrigin: Item.TopLeft
      preferredRendererType: Shape.CurveRenderer
      ShapePath {
        strokeColor: icon.color; strokeWidth: 1.7; fillColor: "transparent"
        capStyle: ShapePath.RoundCap; joinStyle: ShapePath.RoundJoin
        PathSvg { path: icon.paths[icon.name] || "" }
      }
    }
  }

  component Tap: MouseArea {
    id: tap
    property string action: ""
    property string value: ""
    hoverEnabled: true
    cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
    onClicked: if (action) body.act(action, value)
  }

  component HeaderChip: Rectangle {
    id: chip
    property string label: ""
    property real px: 10.5
    property int w: 650
    property bool dot: true
    height: Math.max(20 * body.u, (13.7 * body.textScale + 5.5) * body.u)
    width: chipRow.implicitWidth + (chip.dot ? 23 : 14) * body.u
    radius: body.rr(5)
    color: Qt.rgba(body.cAccent.r, body.cAccent.g, body.cAccent.b, 0.14)
    border.width: body.hair
    border.color: Qt.rgba(body.cAccent.r, body.cAccent.g, body.cAccent.b, 0.36)
    Row {
      id: chipRow
      x: 7 * body.u
      anchors.verticalCenter: parent.verticalCenter
      spacing: 5 * body.u
      Rectangle {
        visible: chip.dot
        width: 4 * body.u
        height: width
        radius: width / 2
        color: body.cAccent
        anchors.verticalCenter: parent.verticalCenter
      }
      T {
        anchors.verticalCenter: parent.verticalCenter
        text: chip.label
        px: chip.px
        w: chip.w
        color: body.cAccent
        font.letterSpacing: 0.35 * body.u
      }
    }
  }

  component Hairline: Rectangle {
    height: body.hair
    color: body.cLineSoft
  }

  component Switch: Rectangle {
    id: sw
    property bool on: false
    width: 32 * body.u
    height: 18 * body.u
    radius: Math.min(height / 2, body.rr(9))
    color: on ? body.cSwitchOn : body.cTrack
    Behavior on color { ColorAnimation { duration: body.reduceMotion ? 0 : 150 } }
    Rectangle {
      width: 12 * body.u; height: width; radius: Math.min(width / 2, body.rr(6))
      y: 3 * body.u
      x: (sw.on ? 17 : 3) * body.u
      color: sw.on ? body.cOnKnob : body.cKnob
      Behavior on x {
        NumberAnimation {
          duration: body.reduceMotion ? 0 : 150
          easing.type: Easing.OutCubic
        }
      }
    }
  }

  component IconButton: Item {
    id: ib
    property string icon: ""
    property string action: ""
    property bool interactive: true
    property color tint: body.cMuted
    width: 30 * body.u
    height: 30 * body.u
    Rectangle {
      anchors.fill: parent
      radius: width / 2
      color: ibTap.containsMouse && ib.interactive ? body.cHover : "transparent"
      Behavior on color { ColorAnimation { duration: body.reduceMotion ? 0 : 90 } }
    }
    Icon {
      anchors.centerIn: parent
      name: ib.icon
      size: 15
      color: ib.tint
      opacity: ib.interactive ? 1 : 0.4
      scale: ibTap.pressed ? 0.84 : (ibTap.containsMouse && ib.interactive ? 1.08 : 1.0)
      Behavior on scale {
        NumberAnimation { duration: body.reduceMotion ? 0 : 130; easing.type: Easing.OutBack }
      }
    }
    Tap {
      id: ibTap
      anchors.fill: parent
      action: ib.action
      enabled: ib.interactive
    }
  }

  component ToggleTile: Rectangle {
    id: tile
    property string label: ""
    property bool on: false
    property string action: ""
    property bool interactive: true
    height: 40 * body.u
    radius: body.rr(8)
    color: tileTap.containsMouse && interactive ? body.cSurfaceHi : body.cSurface
    border.width: body.hair
    border.color: tile.on ? Qt.rgba(body.cAccent.r, body.cAccent.g, body.cAccent.b, 0.4) : body.cLine
    opacity: interactive ? 1 : 0.5
    scale: tileTap.pressed ? 0.985 : 1.0
    Behavior on color { ColorAnimation { duration: body.reduceMotion ? 0 : 140 } }
    Behavior on border.color { ColorAnimation { duration: body.reduceMotion ? 0 : 160 } }
    Behavior on scale {
      NumberAnimation { duration: body.reduceMotion ? 0 : 110; easing.type: Easing.OutCubic }
    }
    T {
      anchors.left: parent.left
      anchors.leftMargin: 10 * body.u
      anchors.right: sw.left
      anchors.rightMargin: 6 * body.u
      anchors.verticalCenter: parent.verticalCenter
      text: tile.label
      px: 12.5
      w: 500
    }
    Switch {
      id: sw
      anchors.right: parent.right
      anchors.rightMargin: 9 * body.u
      anchors.verticalCenter: parent.verticalCenter
      on: tile.on
    }
    Tap {
      id: tileTap
      anchors.fill: parent
      action: tile.action
      enabled: tile.interactive
    }
  }

  // Compact label + switch used inline in a section header.
  component InlineToggle: Item {
    id: it
    property string label: ""
    property bool on: false
    property string action: ""
    property bool interactive: true
    implicitWidth: itRow.implicitWidth
    implicitHeight: 26 * body.u
    opacity: interactive ? 1 : 0.5
    scale: itTap.pressed ? 0.95 : 1.0
    Behavior on scale {
      NumberAnimation { duration: body.reduceMotion ? 0 : 110; easing.type: Easing.OutCubic }
    }
    Row {
      id: itRow
      anchors.right: parent.right
      anchors.verticalCenter: parent.verticalCenter
      spacing: 7 * body.u
      T {
        anchors.verticalCenter: parent.verticalCenter
        text: it.label
        px: 12
        w: 500
        color: it.on ? body.cText : body.cMuted
      }
      Switch {
        anchors.verticalCenter: parent.verticalCenter
        on: it.on
      }
    }
    Tap {
      id: itTap
      anchors.fill: parent
      action: it.action
      enabled: it.interactive
    }
  }

  component Btn: Rectangle {
    id: btn
    property string label: ""
    property string action: ""
    property string value: ""
    property bool primary: true
    property bool interactive: true
    implicitHeight: 40 * body.u
    radius: body.rr(8)
    color: !interactive ? body.cTrack
      : btnTap.pressed ? (primary ? Qt.darker(body.cAccent, 1.08) : body.cPress)
      : btnTap.containsMouse ? (primary ? Qt.lighter(body.cAccent, 1.08) : body.cSurfaceHi)
      : primary ? body.cAccent : "transparent"
    border.width: primary ? 0 : body.hair
    border.color: body.cLine
    opacity: btnTap.pressed ? 0.9 : (interactive ? 1 : 0.5)
    scale: btnTap.pressed ? 0.975 : 1.0
    Behavior on color { ColorAnimation { duration: body.reduceMotion ? 0 : 110 } }
    Behavior on scale {
      NumberAnimation { duration: body.reduceMotion ? 0 : 110; easing.type: Easing.OutCubic }
    }
    T {
      anchors.centerIn: parent
      width: parent.width - 20 * body.u
      horizontalAlignment: Text.AlignHCenter
      text: btn.label
      px: 14
      w: btn.primary ? 600 : 500
      color: btn.primary ? body.cInk : body.cText
    }
    Tap {
      id: btnTap
      anchors.fill: parent
      action: btn.action
      value: btn.value
      enabled: btn.interactive
    }
  }

  // Slim scrollbar sitting inside a list's container.
  component ScrollBar: Rectangle {
    property var target: null
    visible: target && target.contentHeight > target.height + 1
    anchors.right: parent.right
    anchors.rightMargin: 2 * body.u
    width: 2 * body.u
    radius: width / 2
    height: target ? Math.max(18 * body.u, target.height * target.height / target.contentHeight) : 0
    y: target ? Math.min(target.height - height, target.contentY / Math.max(1, target.contentHeight - target.height) * (target.height - height)) : 0
    color: body.cMuted
    opacity: target && (target.moving || target.flicking) ? 0.95 : 0.45
    Behavior on opacity { NumberAnimation { duration: body.reduceMotion ? 0 : 180 } }
    z: 3
  }

  // ---------------------------------------------------------------- background

  Rectangle {
    anchors.fill: parent
    color: body.cBg
  }

  // Ordered-dither gradient: a broad shadow wash from the upper right and lighter
  // accent washes from the upper left, rendered as a fine 8x8 Bayer field that
  // dissolves into the page. Mirrors the app window's backdrop.
  Canvas {
    id: dither
    x: 0; y: 0
    width: body.width
    height: Math.round(164 * body.u)
    antialiasing: false
    renderStrategy: Canvas.Immediate
    property real dotKey: body.u
    property color dotColor: body.cDither
    property color washColor: body.cWash
    onDotColorChanged: requestPaint()
    onWashColorChanged: requestPaint()
    onDotKeyChanged: requestPaint()
    onWidthChanged: requestPaint()
    onHeightChanged: requestPaint()

    onPaint: {
      var ctx = getContext("2d")
      ctx.clearRect(0, 0, width, height)
      if (width <= 0 || height <= 0) return
      ctx.fillStyle = body.rgbaString(body.cBg, 1)
      ctx.fillRect(0, 0, width, height)
      // Subtle continuous veils under the dots keep the wash gradient smooth.
      function veil(cx, cy, r, alpha) {
        var g = ctx.createRadialGradient(cx, cy, 0, cx, cy, r)
        g.addColorStop(0, body.rgbaString(body.cWash, alpha))
        g.addColorStop(1, body.rgbaString(body.cWash, 0))
        ctx.fillStyle = g
        ctx.fillRect(0, 0, width, height)
      }
      veil(width * 0.15, -height * 0.16, width * 0.85, 0.045)
      veil(width * 0.46, -height * 0.10, width * 0.62, 0.02)
      var cell = Math.max(2, Math.round(2 * body.u))
      var cols = Math.ceil(width / cell)
      var rows = Math.ceil(height / cell)
      var bayer = [
        0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26,
        12, 44, 4, 36, 14, 46, 6, 38, 60, 28, 52, 20, 62, 30, 54, 22,
        3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25,
        15, 47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21
      ]
      var shadow = []
      var light = []
      var both = []
      for (var y = 0; y < rows; y++) {
        var ny = (y + 0.5) / rows
        for (var x = 0; x < cols; x++) {
          var nx = (x + 0.5) / cols
          var th = (bayer[(y & 7) * 8 + (x & 7)] + 0.5) / 64
          var thL = (bayer[((y + 5) & 7) * 8 + ((x + 3) & 7)] + 0.5) / 64
          var dx = (nx - 0.74) * 1.05
          var dy = (ny + 0.06) * 1.32
          var bloom = Math.pow(Math.max(0, 1 - Math.sqrt(dx * dx + dy * dy)), 1.65)
          var top = Math.pow(1 - ny, 2.2) * (0.30 + 0.70 * nx)
          var shadowCov = Math.min(0.42, bloom * 0.40 + top * 0.13)
          var lx = (nx - 0.15) * 1.18
          var ly = (ny + 0.16) * 1.08
          var l1 = Math.pow(Math.max(0, 1 - Math.sqrt(lx * lx + ly * ly)), 1.55)
          var lx2 = (nx - 0.46) * 1.85
          var ly2 = (ny + 0.10) * 1.15
          var l2 = Math.pow(Math.max(0, 1 - Math.sqrt(lx2 * lx2 + ly2 * ly2)), 2.0)
          var lightCov = Math.min(0.18, l1 * 0.14 + l2 * 0.055)
          var isShadow = shadowCov > th
          var isLight = lightCov > thL
          if (isShadow && isLight) both.push([x, y])
          else if (isShadow) shadow.push([x, y])
          else if (isLight) light.push([x, y])
        }
      }
      function paint(cells, style) {
        if (cells.length === 0) return
        ctx.fillStyle = style
        for (var i = 0; i < cells.length; i++) {
          ctx.fillRect(cells[i][0] * cell, cells[i][1] * cell, cell, cell)
        }
      }
      paint(shadow, body.rgbaString(body.cDither, 1))
      paint(light, body.rgbaString(body.cWash, 1))
      var mixed = Qt.rgba(
        (body.cDither.r + body.cWash.r) / 2,
        (body.cDither.g + body.cWash.g) / 2,
        (body.cDither.b + body.cWash.b) / 2, 1)
      paint(both, body.rgbaString(mixed, 1))
    }
  }

  Rectangle {
    x: 0
    y: Math.round(98 * body.u)
    width: parent.width
    height: Math.round(66 * body.u)
    gradient: Gradient {
      GradientStop { position: 0; color: Qt.rgba(body.cBg.r, body.cBg.g, body.cBg.b, 0) }
      GradientStop { position: 1; color: body.cBg }
    }
  }

  // ---------------------------------------------------------------- header

  Rectangle {
    id: brandPill
    x: body.pad; y: 10 * body.u + (1 - body.reveal) * 4 * body.u
    opacity: body.reveal
    height: 30 * body.u
    width: brandRow.implicitWidth + 22 * body.u
    radius: Math.min(height / 2, body.rr(15))
    color: Qt.rgba(body.cBg.r, body.cBg.g, body.cBg.b, 0.88)
    // No outline on the icon container: a soft shadow lifts it off the dither field.
    layer.enabled: true
    layer.effect: MultiEffect {
      shadowEnabled: true
      shadowColor: Qt.rgba(0, 0, 0, 0.62)
      shadowBlur: 0.55
      shadowVerticalOffset: 2 * body.u
      shadowHorizontalOffset: 0
    }

    Row {
      id: brandRow
      x: 11 * body.u
      anchors.verticalCenter: parent.verticalCenter
      spacing: 7 * body.u
      Mark {
        anchors.verticalCenter: parent.verticalCenter
        height: 15 * body.u
        width: height * 21 / 19
        color: body.cText
      }
      T {
        anchors.verticalCenter: parent.verticalCenter
        text: body.t("title", "Refect")
        px: 13
        w: 500
        font.letterSpacing: -0.39 * body.u
      }
    }
  }

  Rectangle {
    id: toolsPill
    anchors.right: parent.right
    anchors.rightMargin: body.pad
    y: 10 * body.u + (1 - body.reveal) * 4 * body.u
    opacity: body.reveal
    width: 64 * body.u
    height: 30 * body.u
    radius: Math.min(height / 2, body.rr(15))
    color: Qt.rgba(body.cBg.r, body.cBg.g, body.cBg.b, 0.88)
    // No outline on the icon container: a soft shadow lifts it off the dither field.
    layer.enabled: true
    layer.effect: MultiEffect {
      shadowEnabled: true
      shadowColor: Qt.rgba(0, 0, 0, 0.62)
      shadowBlur: 0.55
      shadowVerticalOffset: 2 * body.u
      shadowHorizontalOffset: 0
    }

    Row {
      anchors.centerIn: parent
      IconButton {
        icon: "power"
        action: "bypass"
        interactive: !!body.status && !body.busy
        tint: body.bypassed ? body.cRed : body.cAccent
      }
      IconButton {
        icon: "refresh"
        action: "refresh"
        interactive: !body.busy
        tint: body.cMuted
      }
    }
  }

  // ---------------------------------------------------------------- content

  Flickable {
    id: flick
    x: 0; y: 52 * body.u + (1 - body.reveal) * 6 * body.u
    opacity: body.reveal
    width: body.width
    height: Math.max(0, (body.height - body.pad - 40 * body.u) - 10 * body.u - y)
    contentWidth: width
    contentHeight: column.height + 6 * body.u
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    flickableDirection: Flickable.VerticalFlick

    Column {
      id: column
      x: body.pad
      width: flick.width - 2 * body.pad
      spacing: 0

      Item { width: 1; height: 4 * body.u }

      Item {
        width: parent.width
        height: heroCol.height

        Column {
          id: heroCol
          width: parent.width
          spacing: 4 * body.u

          T {
            width: parent.width
            text: body.preset ? String(body.preset.name)
              : (body.errorText ? body.errorText : body.t("loading", "Reading audio state…"))
            px: 24
            w: 600
            lh: 1.05
            font.letterSpacing: -0.48 * body.u
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
          }
          T {
            width: parent.width
            visible: !!body.preset || body.errorText === ""
            text: body.subtitle
            px: 13
            lh: 1.35
            color: body.cMuted
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
          }
          T {
            visible: !!body.status && body.errorText !== ""
            width: parent.width
            text: body.errorText
            px: 12
            lh: 1.35
            color: body.cRed
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
          }
        }
      }

      Item { width: 1; height: 16 * body.u }

      Item {
        width: parent.width
        height: presetChip.height
        HeaderChip {
          id: presetChip
          label: body.t("section.preset", "Presets")
        }
        T {
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          visible: body.library.length > 0
          text: String(body.library.length)
          px: 12
          color: body.cMuted
          num: true
        }
      }

      Item { width: 1; height: 6 * body.u }

      Item {
        width: parent.width
        height: body.library.length > 0
          ? Math.min(body.library.length * body.presetRowH, body.presetRowH * body.visiblePresetRows)
          : 44 * body.u

        ListView {
          id: presetList
          anchors.fill: parent
          visible: body.library.length > 0
          clip: true
          spacing: 0
          boundsBehavior: Flickable.StopAtBounds
          model: body.library
          property int lastActive: -1

          // Only follow the active preset when it actually changes. Status
          // polls and wheel scrolling must never pull the list back.
          function syncActive() {
            if (body.activePresetIndex >= 0 && body.activePresetIndex !== lastActive) {
              lastActive = body.activePresetIndex
              positionViewAtIndex(body.activePresetIndex, ListView.Contain)
            }
          }
          Component.onCompleted: Qt.callLater(syncActive)
          onCountChanged: if (count > 0) Qt.callLater(syncActive)
          Connections {
            target: body
            function onActivePresetIndexChanged() { Qt.callLater(presetList.syncActive) }
          }

          delegate: Rectangle {
            id: prow
            required property var modelData
            required property int index
            readonly property bool active: body.activePresetIndex === index
            readonly property bool edited: prow.modelData.modified === true
            width: ListView.view.width
            height: body.presetRowH
            radius: body.rr(6)
            color: active ? body.cSurface
              : prowTap.containsMouse && body.interactive ? body.cHover
              : "transparent"
            scale: prowTap.pressed ? 0.985 : 1.0
            Behavior on color { ColorAnimation { duration: body.reduceMotion ? 0 : 140 } }
            Behavior on scale {
              NumberAnimation { duration: body.reduceMotion ? 0 : 110; easing.type: Easing.OutCubic }
            }

            Column {
              anchors.left: parent.left
              anchors.leftMargin: 10 * body.u
              anchors.right: prowActions.left
              anchors.rightMargin: 8 * body.u
              anchors.verticalCenter: parent.verticalCenter
              spacing: 1 * body.u
              T {
                width: parent.width
                text: String(prow.modelData.name || "")
                px: 13.5
                w: prow.active ? 600 : 500
              }
              Row {
                width: parent.width
                visible: !!prow.modelData.group
                spacing: 4 * body.u
                Rectangle {
                  width: 4 * body.u
                  height: width
                  radius: width / 2
                  color: body.cAccent
                  anchors.verticalCenter: parent.verticalCenter
                }
                T {
                  width: parent.width - 8 * body.u
                  text: String(prow.modelData.group || "")
                  px: 10.5
                  w: 600
                  color: body.cAccent
                  font.letterSpacing: 0.2 * body.u
                }
              }
            }
            Row {
              id: prowActions
              anchors.right: parent.right
              anchors.rightMargin: 8 * body.u
              anchors.verticalCenter: parent.verticalCenter
              spacing: 4 * body.u
              z: 2
              Item {
                visible: prow.edited
                width: 16 * body.u
                height: 24 * body.u
                Icon {
                  anchors.centerIn: parent
                  name: "pencil"
                  size: 11.5
                  color: body.cAccent
                }
              }
              Item {
                visible: prow.edited
                width: 24 * body.u
                height: 24 * body.u
                Rectangle {
                  anchors.fill: parent
                  radius: width / 2
                  color: revTap.containsMouse && body.interactive ? body.cSurfaceHi : "transparent"
                  Behavior on color { ColorAnimation { duration: body.reduceMotion ? 0 : 90 } }
                }
                Icon {
                  anchors.centerIn: parent
                  name: "revert"
                  size: 12.5
                  color: body.cAccent
                  opacity: body.interactive ? 1 : 0.4
                  scale: revTap.pressed ? 0.84 : (revTap.containsMouse && body.interactive ? 1.08 : 1.0)
                  Behavior on scale {
                    NumberAnimation { duration: body.reduceMotion ? 0 : 120; easing.type: Easing.OutBack }
                  }
                }
                Tap {
                  id: revTap
                  anchors.fill: parent
                  action: "revert"
                  value: String(prow.modelData.name || "")
                  enabled: body.interactive && prow.edited
                }
              }
              Item {
                visible: prow.active
                width: 18 * body.u
                height: 24 * body.u
                Icon {
                  anchors.centerIn: parent
                  name: "check"
                  size: 13
                  color: body.cAccent
                  opacity: prow.active ? 1 : 0
                  scale: prow.active ? 1 : 0.55
                  Behavior on opacity { NumberAnimation { duration: body.reduceMotion ? 0 : 150 } }
                  Behavior on scale {
                    NumberAnimation { duration: body.reduceMotion ? 0 : 200; easing.type: Easing.OutBack }
                  }
                }
              }
            }
            Tap {
              id: prowTap
              anchors.left: parent.left
              anchors.top: parent.top
              anchors.bottom: parent.bottom
              anchors.right: prow.edited ? prowActions.left : parent.right
              action: "preset"
              value: String(prow.modelData.name || "")
              enabled: body.interactive && !prow.active
            }
          }
        }

        T {
          visible: body.library.length === 0
          anchors.fill: parent
          verticalAlignment: Text.AlignVCenter
          text: body.t("presets.empty", "No presets found")
          px: 13
          color: body.cMuted
        }
        ScrollBar { target: presetList }
      }

      Item { width: 1; height: 16 * body.u }

      Item {
        width: parent.width
        height: Math.max(22 * body.u, outputChip.height)
        HeaderChip {
          id: outputChip
          anchors.left: parent.left
          anchors.verticalCenter: parent.verticalCenter
          label: body.t("section.output", "Output")
        }
        InlineToggle {
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          label: body.t("output.auto", "Auto output")
          on: body.autoOutput
          action: "auto-output"
          interactive: body.interactive
        }
      }

      Item { width: 1; height: 6 * body.u }

      Item {
        width: parent.width
        height: body.outputs.length > 0
          ? Math.min(body.outputs.length * body.outputRowH, body.outputRowH * body.visibleOutputRows)
          : 38 * body.u

        ListView {
          id: outputList
          anchors.fill: parent
          visible: body.outputs.length > 0
          clip: true
          boundsBehavior: Flickable.StopAtBounds
          model: body.outputs

          delegate: Rectangle {
            id: orow
            required property var modelData
            required property int index
            readonly property string link: {
              var n = String(orow.modelData.name || "")
              return body.autoload[n] ? String(body.autoload[n]) : ""
            }
            width: ListView.view.width
            height: body.outputRowH
            radius: body.rr(6)
            color: orow.modelData.selected === true ? body.cSurface
              : orowTap.containsMouse && body.interactive ? body.cHover
              : "transparent"
            scale: orowTap.pressed ? 0.985 : 1.0
            Behavior on color { ColorAnimation { duration: body.reduceMotion ? 0 : 140 } }
            Behavior on scale {
              NumberAnimation { duration: body.reduceMotion ? 0 : 110; easing.type: Easing.OutCubic }
            }

            // Crisp antialiased ring + dot radio (avoids Shape/CurveRenderer pixelation at small sizes).
            Rectangle {
              id: radio
              anchors.left: parent.left
              anchors.leftMargin: 10 * body.u
              anchors.verticalCenter: parent.verticalCenter
              width: Math.round(12 * body.u)
              height: width
              radius: width / 2
              color: "transparent"
              border.width: Math.max(1, Math.round(1.4 * body.u))
              border.color: orow.modelData.selected === true ? body.cAccent : body.cLine
              antialiasing: true
              Behavior on border.color { ColorAnimation { duration: body.reduceMotion ? 0 : 150 } }
              Rectangle {
                anchors.centerIn: parent
                width: Math.max(4, Math.round(radio.width * 0.48))
                height: width
                radius: width / 2
                color: body.cAccent
                antialiasing: true
                opacity: orow.modelData.selected === true ? 1 : 0
                scale: orow.modelData.selected === true ? 1 : 0.4
                Behavior on opacity { NumberAnimation { duration: body.reduceMotion ? 0 : 150 } }
                Behavior on scale {
                  NumberAnimation { duration: body.reduceMotion ? 0 : 180; easing.type: Easing.OutBack }
                }
              }
            }
            T {
              anchors.left: radio.right
              anchors.leftMargin: 9 * body.u
              anchors.right: olink.visible ? olink.left : parent.right
              anchors.rightMargin: 10 * body.u
              anchors.verticalCenter: parent.verticalCenter
              text: String(orow.modelData.label || orow.modelData.name || "")
              px: 13
              w: orow.modelData.selected === true ? 500 : 400
              color: orow.modelData.selected === true ? body.cText : body.cMuted
            }
            T {
              id: olink
              visible: orow.link !== ""
              anchors.right: parent.right
              anchors.rightMargin: 10 * body.u
              anchors.verticalCenter: parent.verticalCenter
              width: Math.min(implicitWidth, parent.width * 0.32)
              text: orow.link
              px: 11
              color: body.cMuted
            }
            Hairline {
              visible: orow.index < body.outputs.length - 1
              anchors.bottom: parent.bottom
              width: parent.width
              opacity: 0.55
            }
            Tap {
              id: orowTap
              anchors.fill: parent
              action: "output"
              value: String(orow.modelData.index)
              enabled: body.interactive && orow.modelData.selected !== true
            }
          }
        }

        T {
          visible: body.outputs.length === 0
          anchors.fill: parent
          verticalAlignment: Text.AlignVCenter
          text: body.t("outputs.empty", "No output devices")
          px: 13
          color: body.cMuted
        }
        ScrollBar { target: outputList }
      }

      Item {
        id: autoloadWrap
        width: parent.width
        clip: true
        // Only meaningful when there is another output to switch between,
        // or when the current output already has a preset remembered.
        readonly property bool shown: body.outputs.length > 1 || body.autoloadOn || body.linkedPreset !== ""
        height: shown ? 52 * body.u : 0
        Behavior on height {
          NumberAnimation { duration: body.reduceMotion ? 0 : 200; easing.type: Easing.OutCubic }
        }

        ToggleTile {
          anchors.left: parent.left
          anchors.right: parent.right
          anchors.bottom: parent.bottom
          height: 42 * body.u
          opacity: autoloadWrap.shown ? 1 : 0
          label: body.t("autoload.toggle", "Autoload on this output")
          on: body.autoloadOn
          action: "autoload"
          interactive: body.canLink
          Behavior on opacity { NumberAnimation { duration: body.reduceMotion ? 0 : 160 } }
        }
      }

      Item { width: 1; height: 10 * body.u }
    }
  }

  // Bottom fade hint when the content extends past the flickable edge.
  Rectangle {
    visible: flick.contentHeight > flick.height + 1 && !flick.atYEnd
    x: 0
    y: body.footerTop - 18 * body.u
    width: body.width
    height: 18 * body.u
    gradient: Gradient {
      GradientStop { position: 0; color: Qt.rgba(body.cBg.r, body.cBg.g, body.cBg.b, 0) }
      GradientStop { position: 1; color: body.cBg }
    }
  }

  // ---------------------------------------------------------------- footer

  readonly property real footerTop: body.height - body.pad - 40 * body.u

  Item {
    id: footer
    x: body.pad
    y: body.footerTop + (1 - body.reveal) * 4 * body.u
    opacity: body.reveal
    width: body.width - 2 * body.pad
    height: 40 * body.u

    Btn {
      anchors.fill: parent
      label: body.t("action.open", "Open Refect")
      action: "open"
      primary: true
    }
  }

  // Work under way: a short line travelling along the top edge.
  Item {
    visible: body.busy
    x: 0; y: 0
    width: body.width; height: body.hair
    clip: true
    Rectangle {
      width: body.width * 0.34
      height: parent.height
      color: body.cAccent
      SequentialAnimation on x {
        running: body.busy && !body.reduceMotion
        loops: Animation.Infinite
        NumberAnimation { from: 0; to: body.width * 0.66; duration: 1100; easing.type: Easing.InOutQuad }
        NumberAnimation { from: body.width * 0.66; to: 0; duration: 1100; easing.type: Easing.InOutQuad }
      }
    }
  }
}

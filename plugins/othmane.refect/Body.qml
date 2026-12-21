import QtQuick
import QtQuick.Shapes

// Refect's bar panel, drawn in the compact style of Omarchy's Local AI panel
// with an ordered-dither gradient behind the header instead of a picture.
// Colours, corner softness, typography and dither tone follow the running
// app's resolved appearance; the Local AI palette is the offline fallback.
// Every length is in Refect panel units (312 wide), times `u`.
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
  readonly property real pad: 14 * u
  readonly property real hair: Math.max(1, Math.round(u))
  readonly property real presetRowH: (40 + Math.max(0, textScale - 1) * 28) * u
  readonly property real outputRowH: 34 * u
  readonly property real visiblePresetRows: 4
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
    grid: "#2a2928", dither: "#39342e"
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
  readonly property real corner: look ? Math.max(0.2, Number(look.corner_factor) || 1) : 1
  readonly property real textScale: look ? Math.max(0.8, Math.min(1.3, Number(look.text_scale) || 1)) : 1
  readonly property string appFont: look ? String(look.font || "") : ""

  readonly property var preset: status && status.preset ? status.preset : null
  readonly property var library: {
    if (!status || !Array.isArray(status.library)) return []
    return status.library.filter(function(e) { return e && e.name })
  }
  readonly property var outputs: status && Array.isArray(status.outputs) ? status.outputs : []
  readonly property bool bypassed: status ? status.bypass === true : false
  readonly property bool autoPreamp: status ? status.auto_preamp === true : false
  readonly property bool autoOutput: status ? status.auto_output !== false : true
  readonly property var autoload: status && status.autoload ? status.autoload : ({})
  readonly property string selectedOutput: status && status.output ? String(status.output) : ""
  readonly property string linkedPreset: selectedOutput && autoload[selectedOutput] ? String(autoload[selectedOutput]) : ""
  readonly property bool online: !!status
  readonly property bool interactive: online && !busy
  readonly property bool canLink: interactive && !!preset
  readonly property bool canNext: interactive && outputs.length > 1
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
  readonly property string autoloadLine: String(body.t("autoload.current", "Autoload: %1"))
    .replace("%1", linkedPreset || body.t("autoload.none", "none"))

  signal act(string action, string value)
  signal dismissed()

  function t(key, fallback) {
    if (body.strings && typeof body.strings.t === "function") {
      var v = body.strings.t(key)
      if (v !== key && v !== undefined && v !== null) return String(v)
    }
    return fallback !== undefined ? fallback : key
  }

  implicitWidth: Math.round(312 * u)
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
      next: "M9 6l6 6-6 6"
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
    border.color: body.cLine
    opacity: interactive ? 1 : 0.5
    Behavior on color { ColorAnimation { duration: body.reduceMotion ? 0 : 110 } }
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
    opacity: btnTap.pressed ? 0.82 : (interactive ? 1 : 0.5)
    Behavior on color { ColorAnimation { duration: body.reduceMotion ? 0 : 90 } }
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
    opacity: target && (target.moving || target.flicking) ? 0.9 : 0.45
    z: 3
  }

  // ---------------------------------------------------------------- background

  Rectangle {
    anchors.fill: parent
    color: body.cBg
  }

  // Ordered-dither gradient: a soft bone glow in the upper right that breaks
  // into a 4x4 Bayer dot field and fades into the page.
  Canvas {
    id: dither
    x: 0; y: 0
    width: body.width
    height: Math.round(164 * body.u)
    antialiasing: false
    renderStrategy: Canvas.Immediate
    property real dotKey: body.u
    property color dotColor: body.cDither
    onDotColorChanged: requestPaint()
    onDotKeyChanged: requestPaint()
    onWidthChanged: requestPaint()
    onHeightChanged: requestPaint()

    onPaint: {
      var ctx = getContext("2d")
      ctx.clearRect(0, 0, width, height)
      if (width <= 0 || height <= 0) return
      var cell = Math.max(2, Math.round(2 * body.u))
      var cols = Math.ceil(width / cell)
      var rows = Math.ceil(height / cell)
      var bayer = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5]
      for (var y = 0; y < rows; y++) {
        var ny = y / Math.max(1, rows - 1)
        for (var x = 0; x < cols; x++) {
          var nx = x / Math.max(1, cols - 1)
          var dx = (nx - 0.68) * 1.12
          var dy = (ny - 0.02) * 1.28
          var d = Math.sqrt(dx * dx + dy * dy)
          var g = Math.max(0, 1 - d)
          g = Math.pow(g, 1.35) * (1 - ny * ny)
          var intensity = Math.min(0.44, g)
          var threshold = (bayer[(y % 4) * 4 + (x % 4)] + 0.5) / 16
          if (intensity > threshold) {
            ctx.fillStyle = body.rgbaString(body.cDither, 1)
            ctx.fillRect(x * cell, y * cell, cell, cell)
          }
        }
      }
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
    x: body.pad; y: 10 * body.u
    height: 30 * body.u
    width: brandRow.implicitWidth + 22 * body.u
    radius: Math.min(height / 2, body.rr(15))
    color: Qt.rgba(body.cBg.r, body.cBg.g, body.cBg.b, 0.72)
    border.width: body.hair
    border.color: body.cLine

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
    y: 10 * body.u
    width: 64 * body.u
    height: 30 * body.u
    radius: Math.min(height / 2, body.rr(15))
    color: Qt.rgba(body.cBg.r, body.cBg.g, body.cBg.b, 0.72)
    border.width: body.hair
    border.color: body.cLine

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
    x: 0; y: 52 * body.u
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

      Item { width: 1; height: 14 * body.u }

      Row {
        id: quickRow
        width: parent.width
        height: 40 * body.u
        spacing: 8 * body.u

        ToggleTile {
          width: (quickRow.width - quickRow.spacing) / 2
          height: quickRow.height
          label: body.t("autoPreamp", "Auto preamp")
          on: body.autoPreamp
          action: "auto-preamp"
          interactive: body.interactive
        }
        ToggleTile {
          width: (quickRow.width - quickRow.spacing) / 2
          height: quickRow.height
          label: body.t("output.auto", "Auto output")
          on: body.autoOutput
          action: "auto-output"
          interactive: body.interactive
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

          function syncActive() {
            if (body.activePresetIndex >= 0 && body.activePresetIndex !== lastActive) {
              lastActive = body.activePresetIndex
              positionViewAtIndex(body.activePresetIndex, ListView.Contain)
            }
          }
          function resetActive() {
            lastActive = -1
            Qt.callLater(syncActive)
          }
          onCountChanged: resetActive()
          onModelChanged: resetActive()
          onHeightChanged: Qt.callLater(syncActive)
          Connections {
            target: body
            function onStatusChanged() { presetList.resetActive() }
            function onActivePresetIndexChanged() { Qt.callLater(presetList.syncActive) }
          }

          delegate: Rectangle {
            id: prow
            required property var modelData
            required property int index
            readonly property bool active: body.activePresetIndex === index
            width: ListView.view.width
            height: body.presetRowH
            radius: body.rr(6)
            color: active ? body.cSurface
              : prowTap.containsMouse && body.interactive ? body.cHover
              : "transparent"
            Behavior on color { ColorAnimation { duration: body.reduceMotion ? 0 : 110 } }

            Column {
              anchors.left: parent.left
              anchors.leftMargin: 10 * body.u
              anchors.right: parent.right
              anchors.rightMargin: 28 * body.u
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
            Icon {
              visible: prow.active
              anchors.right: parent.right
              anchors.rightMargin: 10 * body.u
              anchors.verticalCenter: parent.verticalCenter
              name: "check"
              size: 13
              color: body.cAccent
            }
            Tap {
              id: prowTap
              anchors.fill: parent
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
        Item {
          id: nextBtn
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          width: nextLabel.implicitWidth + 14 * body.u
          height: 22 * body.u
          T {
            id: nextLabel
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            text: body.t("output.next", "Next output")
            px: 12
            w: 500
            color: body.canNext ? body.cAccent : body.cMuted
            opacity: body.canNext ? 1 : 0.45
          }
          Tap {
            anchors.fill: parent
            action: "output-next"
            enabled: body.canNext
          }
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
            color: orowTap.containsMouse && body.interactive ? body.cHover : "transparent"
            Behavior on color { ColorAnimation { duration: body.reduceMotion ? 0 : 110 } }

            Rectangle {
              id: radio
              anchors.left: parent.left
              anchors.leftMargin: 10 * body.u
              anchors.verticalCenter: parent.verticalCenter
              width: 9 * body.u; height: width; radius: width / 2
              color: "transparent"
              border.width: Math.max(1, Math.round(1.2 * body.u))
              border.color: orow.modelData.selected ? body.cAccent : body.cLine
              Rectangle {
                visible: orow.modelData.selected === true
                anchors.centerIn: parent
                width: 4.5 * body.u; height: width; radius: width / 2
                color: body.cAccent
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

      Item { width: 1; height: 8 * body.u }

      Item {
        width: parent.width
        height: 30 * body.u
        T {
          anchors.left: parent.left
          anchors.right: autoBtn.left
          anchors.rightMargin: 8 * body.u
          anchors.verticalCenter: parent.verticalCenter
          text: body.autoloadLine
          px: 12
          color: body.linkedPreset !== "" ? body.cText : body.cMuted
        }
        Rectangle {
          id: autoBtn
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          width: autoLabel.implicitWidth + 20 * body.u
          height: 28 * body.u
          radius: body.rr(6)
          color: autoTap.containsMouse && autoTap.enabled ? body.cSurface : "transparent"
          border.width: body.hair
          border.color: body.cLine
          opacity: body.canLink ? 1 : 0.45
          Behavior on color { ColorAnimation { duration: body.reduceMotion ? 0 : 90 } }
          T {
            id: autoLabel
            anchors.centerIn: parent
            text: body.linkedPreset !== ""
              ? body.t("autoload.unlink", "Unlink")
              : body.t("autoload.link", "Link preset")
            px: 12
            w: 500
          }
          Tap {
            id: autoTap
            anchors.fill: parent
            action: "autoload"
            enabled: body.canLink
          }
        }
      }

      Item { width: 1; height: 6 * body.u }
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
    y: body.footerTop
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

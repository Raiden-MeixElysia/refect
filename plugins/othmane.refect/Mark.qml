import QtQuick

// Refect's four faders: short-to-tall rounded bars sitting on a common baseline.
Item {
  id: root

  property color color: "#eceae6"

  implicitWidth: 21
  implicitHeight: 19

  readonly property var heights: [0.33, 0.86, 0.57, 1.0]
  readonly property real barWidth: Math.max(1.5, width * 0.125)

  Repeater {
    model: 4

    Rectangle {
      required property int index
      readonly property real h: root.height * root.heights[index]
      width: root.barWidth
      height: h
      x: root.width * (0.143 + index * 0.238) - width / 2
      y: root.height - height
      radius: width / 2
      color: root.color
    }
  }
}

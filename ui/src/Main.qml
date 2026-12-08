import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

ApplicationWindow {
    id: win
    width: 1220
    height: 980
    minimumWidth: 760
    minimumHeight: 620
    visible: true
    title: "ASTRA 2.0 · System & Governance Console"
    color: "transparent"

    Material.theme: Material.Dark
    Material.accent: daemon.accent

    property bool editing: false
    property int revision: 0
    property string clockText: ""
    property color accent: daemon.accent
    readonly property bool typingInField: targetField.activeFocus || copilotDrawer.typing

    Connections {
        target: daemon
        function onChanged() { win.revision++ }
    }

    Connections {
        target: i18n
        function onChanged() {
            win.clockText = new Date().toLocaleTimeString(Qt.locale(), "HH:mm:ss")
        }
    }

    Timer {
        interval: 1000
        running: true
        repeat: true
        triggeredOnStart: true
        onTriggered: {
            void i18n.language
            win.clockText = new Date().toLocaleTimeString(Qt.locale(), "HH:mm:ss")
        }
    }

    Shortcut {
        sequence: "Q"
        context: Qt.ApplicationShortcut
        enabled: !win.typingInField && !settingsDrawer.opened && !copilotDrawer.opened && !help.opened
        onActivated: Qt.quit()
    }
    Shortcut {
        sequence: "Space"
        context: Qt.ApplicationShortcut
        enabled: !win.typingInField
        onActivated: daemon.paused = !daemon.paused
    }
    Shortcut {
        sequence: "E"
        context: Qt.ApplicationShortcut
        enabled: !win.typingInField
        onActivated: win.editing = !win.editing
    }
    Shortcut {
        sequence: "C"
        context: Qt.ApplicationShortcut
        enabled: !win.typingInField
        onActivated: copilotDrawer.opened ? copilotDrawer.close() : copilotDrawer.open()
    }
    Shortcut {
        sequence: "?"
        context: Qt.ApplicationShortcut
        enabled: !win.typingInField
        onActivated: help.opened ? help.close() : help.open()
    }
    Shortcut {
        sequence: "Escape"
        context: Qt.ApplicationShortcut
        enabled: help.opened || copilotDrawer.opened || settingsDrawer.opened || win.editing
        onActivated: {
            if (help.opened)
                help.close()
            else if (copilotDrawer.opened)
                copilotDrawer.close()
            else if (settingsDrawer.opened)
                settingsDrawer.close()
            else if (win.editing)
                win.editing = false
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: 22
        color: Qt.rgba(0.015, 0.025, 0.038, daemon.glass * 0.72)
        border.color: Qt.rgba(1, 1, 1, 0.12)
        clip: true

        Rectangle {
            x: parent.width * 0.45
            y: -400
            width: 850
            height: 850
            radius: 425
            opacity: 0.10
            gradient: Gradient {
                GradientStop { position: 0; color: win.accent }
                GradientStop { position: 1; color: "transparent" }
            }
        }

        Rectangle {
            x: -300
            y: parent.height - 300
            width: 750
            height: 750
            radius: 375
            opacity: 0.08
            gradient: Gradient {
                GradientStop { position: 0; color: "#588bff" }
                GradientStop { position: 1; color: "transparent" }
            }
        }

        Canvas {
            anchors.fill: parent
            opacity: 0.17
            onWidthChanged: requestPaint()
            onHeightChanged: requestPaint()
            onPaint: {
                var c = getContext("2d")
                c.reset()
                c.fillStyle = "#5f8797"
                for (var x = 18; x < width; x += 28)
                    for (var y = 18; y < height; y += 28)
                        c.fillRect(x, y, 1, 1)
            }
        }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 28
            spacing: 14

            RowLayout {
                Layout.fillWidth: true
                spacing: 16

                Rectangle {
                    width: 42
                    height: 42
                    radius: 12
                    color: "#163136"
                    border.color: win.accent
                    Text {
                        anchors.centerIn: parent
                        text: "Λ"
                        font.pixelSize: 30
                        font.weight: Font.Light
                        color: win.accent
                    }
                }

                ColumnLayout {
                    spacing: 2
                    Text {
                        text: "A S T R A  2.0"
                        font.pixelSize: 22
                        font.weight: Font.DemiBold
                        color: "#eff9ff"
                    }
                    Text {
                        text: qsTr("TELEMETRY · SEED-SAC GUARD · JFP PARADOX")
                        font.pixelSize: 9
                        font.letterSpacing: 1.5
                        color: "#7898a5"
                    }
                }

                Item { Layout.fillWidth: true }

                Text {
                    text: win.clockText
                    color: "#9bb8c2"
                    font.family: "monospace"
                    font.pixelSize: 15
                    visible: win.width > 860
                }
                ToolButton {
                    text: qsTr("L1")
                    onClicked: copilotDrawer.open()
                    ToolTip.text: qsTr("L1 Copilot and event log (C)")
                    ToolTip.visible: hovered
                }
                ToolButton {
                    text: daemon.paused ? qsTr("Resume") : qsTr("Pause")
                    onClicked: daemon.paused = !daemon.paused
                }
                Button {
                    text: win.editing ? qsTr("Done") : qsTr("Edit layout")
                    highlighted: win.editing
                    onClicked: win.editing = !win.editing
                }
                ToolButton {
                    text: "⚙"
                    font.pixelSize: 22
                    onClicked: settingsDrawer.open()
                    ToolTip.text: qsTr("Appearance and tiles")
                    ToolTip.visible: hovered
                }
            }

            Rectangle {
                Layout.fillWidth: true
                height: 1
                color: "#25414a"
            }

            RowLayout {
                Layout.fillWidth: true
                ColumnLayout {
                    spacing: 4
                    Text {
                        text: qsTr("Command center")
                        color: "#e9f4f8"
                        font.pixelSize: 26
                        font.weight: Font.Light
                    }
                    Text {
                        text: win.editing
                            ? qsTr("Arrows reorder · × removes a tile · settings add tiles")
                            : qsTr("Unified Rust daemon · observe-first safety · cryptographic proof.")
                        color: "#7999a5"
                        font.pixelSize: 12
                        wrapMode: Text.WordWrap
                        Layout.maximumWidth: win.width - 180
                    }
                }

                Item { Layout.fillWidth: true }

                Rectangle {
                    implicitWidth: Math.max(114, statusLabel.implicitWidth + 28)
                    implicitHeight: 28
                    radius: 14
                    color: !daemon.connected ? "#2d1a1a" : "#122d2b"
                    border.color: !daemon.connected ? "#6e3434" : "#285a50"
                    visible: win.width > 920
                    Text {
                        id: statusLabel
                        anchors.centerIn: parent
                        text: !daemon.connected ? qsTr("●  OFFLINE")
                            : daemon.paused ? qsTr("●  PAUSED")
                            : qsTr("●  ASTRAD")
                        color: !daemon.connected ? "#ff7b7b" : win.accent
                        font.pixelSize: 10
                        font.letterSpacing: 1
                    }
                }
            }

            // Transient notice banner for RPC feedback (verification, freeze/thaw, errors)
            Rectangle {
                visible: daemon.notice !== ""
                Layout.fillWidth: true
                implicitHeight: 32
                radius: 10
                color: daemon.noticeError ? Qt.rgba(1, 0.35, 0.35, 0.16) : Qt.rgba(0.19, 0.96, 0.65, 0.12)
                border.color: daemon.noticeError ? Qt.rgba(1, 0.35, 0.35, 0.45) : Qt.rgba(0.19, 0.96, 0.65, 0.40)

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 14
                    anchors.rightMargin: 8
                    Text {
                        Layout.fillWidth: true
                        text: daemon.notice
                        color: daemon.noticeError ? "#ffd2d2" : "#d6fff0"
                        font.pixelSize: 11
                        elide: Text.ElideRight
                    }
                    ToolButton {
                        text: "×"
                        implicitHeight: 24
                        implicitWidth: 24
                        onClicked: daemon.clearNotice()
                    }
                }
            }

            ScrollView {
                id: mainScroll
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                contentWidth: availableWidth

                ColumnLayout {
                    width: mainScroll.availableWidth
                    spacing: 14

                    GridLayout {
                        Layout.fillWidth: true
                        columns: win.width >= 1040 ? 3 : 2
                        columnSpacing: 14
                        rowSpacing: 14

                        Repeater {
                            model: daemon.order
                            TelemetryTile {
                                required property string modelData
                                required property int index
                                Layout.fillWidth: true
                                Layout.preferredWidth: 300
                                Layout.preferredHeight: 190
                                metric: {
                                    win.revision
                                    return daemon.card(modelData)
                                }
                                accent: win.accent
                                glass: daemon.glass
                                editing: win.editing
                                serial: index
                                onRemoveRequested: daemon.toggle(modelData)
                                onMoveRequested: function(direction) { daemon.move(modelData, direction) }
                            }
                        }

                        Text {
                            visible: daemon.order.length === 0
                            text: qsTr("Add tiles in settings ⚙")
                            color: "#aec7d1"
                            font.pixelSize: 20
                            Layout.topMargin: 30
                        }
                    }

                    GuardPanel {
                        Layout.fillWidth: true
                        implicitHeight: Math.max(198, (daemon.guard.pending ? daemon.guard.pending.length * 42 : 0) + 198)
                        g: daemon.guard
                        connected: daemon.connected
                        accent: win.accent
                        glass: daemon.glass
                    }

                    ParadoxPanel {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 136
                        s: daemon.paradox
                        chainCheck: daemon.chainCheck
                        accent: win.accent
                        glass: daemon.glass
                    }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                Text {
                    text: daemon.connected
                        ? qsTr("ASTRAD SOCKET  /  1 Hz  ·  %1").arg(daemon.socketPath)
                        : qsTr("WAITING FOR ASTRAD  ·  %1").arg(daemon.socketPath)
                    color: "#678893"
                    font.family: "monospace"
                    font.pixelSize: 10
                    elide: Text.ElideMiddle
                    Layout.fillWidth: true
                }
                Text {
                    text: qsTr("E  layout     C  copilot     SPACE  pause     ?  help")
                    color: "#678893"
                    font.pixelSize: 10
                }
            }
        }
    }

    Drawer {
        id: settingsDrawer
        edge: Qt.RightEdge
        width: 340
        height: win.height
        background: Rectangle {
            color: "#101c24"
            border.color: "#36515c"
        }

        ScrollView {
            anchors.fill: parent
            contentWidth: availableWidth
            clip: true

            ColumnLayout {
                width: settingsDrawer.width - 48
                x: 24
                y: 24
                spacing: 12

                Text {
                    text: qsTr("Your console")
                    color: "#e6f7ff"
                    font.pixelSize: 24
                }

                Text {
                    text: qsTr("Visible tiles")
                    color: win.accent
                    font.pixelSize: 13
                }

                Repeater {
                    model: [
                        { key: "cpu", name: qsTr("Processor") },
                        { key: "memory", name: qsTr("Memory") },
                        { key: "gpu", name: qsTr("Graphics") },
                        { key: "thermal", name: qsTr("CPU temperature") },
                        { key: "disk", name: qsTr("System disk") },
                        { key: "network", name: qsTr("Network") }
                    ]
                    CheckBox {
                        required property var modelData
                        text: modelData.name
                        checked: daemon.order.indexOf(modelData.key) >= 0
                        onClicked: daemon.toggle(modelData.key)
                        Layout.preferredHeight: 30
                    }
                }

                Text {
                    text: qsTr("Language")
                    color: win.accent
                    font.pixelSize: 13
                }

                ComboBox {
                    id: langBox
                    Layout.fillWidth: true
                    readonly property var codes: ["auto", "en", "pl"]
                    model: [qsTr("Automatic (Omarchy)"), "English", "Polski"]
                    currentIndex: Math.max(0, codes.indexOf(i18n.choice))
                    onActivated: i18n.choice = codes[currentIndex]
                }

                Text {
                    text: qsTr("Light colour")
                    color: win.accent
                    font.pixelSize: 13
                }

                ComboBox {
                    Layout.fillWidth: true
                    model: ["Omarchy", qsTr("Ice blue"), qsTr("Amber")]
                    currentIndex: Math.max(0, ["omarchy", "ice", "amber"].indexOf(daemon.palette))
                    onActivated: daemon.palette = ["omarchy", "ice", "amber"][currentIndex]
                }

                Text {
                    text: qsTr("Glass density")
                    color: win.accent
                    font.pixelSize: 13
                }

                Slider {
                    Layout.fillWidth: true
                    from: 0.05
                    to: 0.96
                    value: daemon.glass
                    onMoved: daemon.glass = value
                }

                Text {
                    text: qsTr("Paradox target")
                    color: win.accent
                    font.pixelSize: 13
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8

                    TextField {
                        id: targetField
                        Layout.fillWidth: true
                        text: daemon.paradox.target || "8.8.8.8"
                        placeholderText: "8.8.8.8"
                        onAccepted: {
                            daemon.setParadoxTarget(text)
                            focus = false
                        }
                    }

                    Button {
                        text: qsTr("Apply")
                        onClicked: {
                            daemon.setParadoxTarget(targetField.text)
                            targetField.focus = false
                        }
                    }
                }

                Button {
                    text: qsTr("Restore default layout")
                    Layout.topMargin: 4
                    onClicked: daemon.reset()
                }

                Button {
                    text: qsTr("Close settings")
                    Layout.bottomMargin: 24
                    onClicked: settingsDrawer.close()
                }
            }
        }
    }

    CopilotDrawer {
        id: copilotDrawer
        accent: win.accent
    }

    Popup {
        id: help
        anchors.centerIn: parent
        width: 410
        modal: true
        padding: 24
        ColumnLayout {
            spacing: 12
            Text {
                text: qsTr("ASTRA 2.0 controls")
                color: "white"
                font.pixelSize: 22
            }
            Text {
                text: qsTr("E — reorder and remove tiles\nC — open L1 Copilot & SQLite event log\nSpace — pause UI updates (daemon keeps running)\nEsc — close panels or exit edit mode\nQ — quit UI\n⚙ — tiles, theme, glass, language and Paradox target\n\nAll Freeze/Kill actions require two-step confirmation.")
                color: "#b9d0d9"
                font.pixelSize: 13
                wrapMode: Text.WordWrap
                Layout.fillWidth: true
            }
            Button {
                text: qsTr("Got it")
                onClicked: help.close()
            }
        }
    }
}

import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

// Slide-over drawer for Stage 3: local L1 Copilot (DLP-sanitized) + SQLite WAL event log.
// Keeps the main dashboard completely uncluttered until opened with C or the L1 button.
Drawer {
    id: drawer
    edge: Qt.RightEdge
    width: Math.min(460, Math.max(360, parent ? parent.width * 0.42 : 420))
    height: parent ? parent.height : 800

    property color accent: "#31f7a5"
    property int activeTab: 0
    readonly property bool typing: promptField.activeFocus

    Material.theme: Material.Dark
    Material.accent: drawer.accent

    onOpened: {
        if (activeTab === 1 && daemon.connected)
            daemon.fetchEvents(40)
    }

    background: Rectangle {
        color: "#0e1921"
        border.color: "#36515c"
        border.width: 1
    }

    function eventColor(evType) {
        if (evType === "RED_ENTER" || evType === "TERMINATED") return "#ff6b6b"
        if (evType === "YELLOW_ENTER" || evType === "SIGSTOP_SENT") return "#ffbb66"
        if (evType === "DLP_REDACTION_APPLIED") return "#b18cff"
        return "#6be38b"
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 22
        spacing: 12

        // Header
        RowLayout {
            Layout.fillWidth: true
            spacing: 10
            ColumnLayout {
                spacing: 2
                Layout.fillWidth: true
                Text {
                    text: qsTr("L1 Copilot & Log")
                    color: "#e6f7ff"
                    font.pixelSize: 21
                }
                Text {
                    text: (daemon.l1.model || "local-llm") + " · " + qsTr("DLP filter active")
                    color: "#7898a5"
                    font.family: "monospace"
                    font.pixelSize: 10
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }
            }
            ToolButton {
                text: "×"
                font.pixelSize: 18
                onClicked: drawer.close()
            }
        }

        // Tab switcher
        RowLayout {
            Layout.fillWidth: true
            spacing: 8

            Button {
                Layout.fillWidth: true
                text: qsTr("L1 Copilot")
                highlighted: drawer.activeTab === 0
                implicitHeight: 34
                onClicked: drawer.activeTab = 0
            }

            Button {
                Layout.fillWidth: true
                text: qsTr("SQLite Events")
                highlighted: drawer.activeTab === 1
                implicitHeight: 34
                onClicked: {
                    drawer.activeTab = 1
                    if (daemon.connected)
                        daemon.fetchEvents(40)
                }
            }
        }

        Rectangle {
            Layout.fillWidth: true
            height: 1
            color: "#25414a"
        }

        // ---------------- TAB 0: L1 Copilot ----------------
        ColumnLayout {
            visible: drawer.activeTab === 0
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 10

            // Quick-ask chips (custom glass pills so Material Button insets never clip text)
            Flow {
                Layout.fillWidth: true
                spacing: 8

                Repeater {
                    model: [
                        { label: qsTr("RAM / VRAM"), q: qsTr("Explain current RAM, VRAM and top memory processes.") },
                        { label: qsTr("Paradox network"), q: qsTr("Summarize JFP Paradox network health, latency and jitter.") },
                        { label: qsTr("CPU / Temp"), q: qsTr("Analyze current CPU usage, thermals and disk I/O.") }
                    ]
                    Rectangle {
                        id: chip
                        required property var modelData
                        readonly property bool enabledChip: daemon.connected && !daemon.l1Busy
                        implicitWidth: chipLbl.implicitWidth + 22
                        implicitHeight: 28
                        radius: 14
                        opacity: enabledChip ? 1.0 : 0.45
                        color: chipArea.containsMouse && enabledChip
                            ? Qt.rgba(drawer.accent.r, drawer.accent.g, drawer.accent.b, 0.22)
                            : Qt.rgba(0.14, 0.22, 0.27, 0.90)
                        border.color: chipArea.containsMouse && enabledChip
                            ? drawer.accent
                            : "#35515e"
                        border.width: 1

                        Text {
                            id: chipLbl
                            anchors.centerIn: parent
                            text: chip.modelData.label
                            color: "#e6f5fa"
                            font.pixelSize: 11
                        }

                        MouseArea {
                            id: chipArea
                            anchors.fill: parent
                            enabled: chip.enabledChip
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: daemon.askL1(chip.modelData.q)
                        }
                    }
                }
            }

            // Messages list
            ListView {
                id: chatList
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                spacing: 8
                model: daemon.l1Messages
                onCountChanged: Qt.callLater(function() { chatList.positionViewAtEnd() })

                delegate: Rectangle {
                    required property var modelData
                    width: chatList.width
                    implicitHeight: msgCol.implicitHeight + 18
                    radius: 12
                    color: modelData.role === "user"
                        ? Qt.rgba(drawer.accent.r, drawer.accent.g, drawer.accent.b, 0.12)
                        : (modelData.role === "error"
                            ? Qt.rgba(1, 0.35, 0.35, 0.14)
                            : Qt.rgba(0.08, 0.14, 0.18, 0.92))
                    border.color: modelData.role === "user"
                        ? Qt.rgba(drawer.accent.r, drawer.accent.g, drawer.accent.b, 0.35)
                        : (modelData.role === "error" ? "#8c3b3b" : "#28444f")

                    ColumnLayout {
                        id: msgCol
                        anchors.fill: parent
                        anchors.margins: 10
                        spacing: 4

                        RowLayout {
                            Layout.fillWidth: true
                            Text {
                                text: modelData.role === "user" ? qsTr("YOU")
                                    : (modelData.role === "error" ? qsTr("L1 ERROR") : (modelData.model || "L1"))
                                font.family: "monospace"
                                font.pixelSize: 9
                                color: modelData.role === "error" ? "#ff9b8a" : drawer.accent
                            }
                            Item { Layout.fillWidth: true }
                            Text {
                                visible: (modelData.dlp_redactions || 0) > 0
                                text: qsTr("DLP: %1 redacted").arg(modelData.dlp_redactions)
                                font.family: "monospace"
                                font.pixelSize: 9
                                color: "#b18cff"
                            }
                            Text {
                                text: modelData.ts || ""
                                font.family: "monospace"
                                font.pixelSize: 9
                                color: "#5e7f8a"
                            }
                        }

                        Text {
                            Layout.fillWidth: true
                            text: modelData.text || ""
                            color: modelData.role === "error" ? "#ffd6d6" : "#e6f5fa"
                            font.pixelSize: 12
                            wrapMode: Text.WordWrap
                            textFormat: Text.PlainText
                        }
                    }
                }

                Text {
                    anchors.centerIn: parent
                    width: parent.width - 24
                    visible: daemon.l1Messages.length === 0
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    color: "#7898a5"
                    font.pixelSize: 12
                    text: qsTr("Ask a question about live telemetry, top processes or Paradox health.\nAll prompts pass through SEED-SAC DLP before reaching the local model.")
                }
            }

            // Busy indicator
            Text {
                visible: daemon.l1Busy
                text: qsTr("Thinking locally (%1)…").arg(daemon.l1.model || "L1")
                color: drawer.accent
                font.family: "monospace"
                font.pixelSize: 10
            }

            // Input row
            RowLayout {
                Layout.fillWidth: true
                spacing: 8

                TextField {
                    id: promptField
                    Layout.fillWidth: true
                    enabled: daemon.connected && !daemon.l1Busy
                    placeholderText: qsTr("Ask local L1 about your system…")
                    onAccepted: {
                        if (text.trim().length > 0) {
                            daemon.askL1(text)
                            text = ""
                        }
                    }
                }

                Button {
                    text: qsTr("Send")
                    highlighted: true
                    enabled: daemon.connected && !daemon.l1Busy && promptField.text.trim().length > 0
                    onClicked: {
                        daemon.askL1(promptField.text)
                        promptField.text = ""
                    }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                Text {
                    text: daemon.l1.endpoint || ""
                    font.family: "monospace"
                    font.pixelSize: 9
                    color: "#52737e"
                    elide: Text.ElideMiddle
                    Layout.fillWidth: true
                }
                ToolButton {
                    text: qsTr("Clear")
                    font.pixelSize: 11
                    enabled: daemon.l1Messages.length > 0
                    onClicked: daemon.clearChat()
                }
            }
        }

        // ---------------- TAB 1: SQLite WAL Event Log ----------------
        ColumnLayout {
            visible: drawer.activeTab === 1
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 10

            RowLayout {
                Layout.fillWidth: true
                Text {
                    text: qsTr("Recent events (%1)").arg(daemon.events.length)
                    color: "#9bb8c2"
                    font.pixelSize: 12
                    Layout.fillWidth: true
                }
                Button {
                    text: qsTr("Refresh")
                    topInset: 0
                    bottomInset: 0
                    topPadding: 5
                    bottomPadding: 5
                    leftPadding: 14
                    rightPadding: 14
                    implicitHeight: 30
                    enabled: daemon.connected
                    onClicked: daemon.fetchEvents(40)
                }
            }

            ListView {
                id: eventsList
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                spacing: 6
                model: daemon.events

                delegate: Rectangle {
                    required property var modelData
                    width: eventsList.width
                    implicitHeight: evCol.implicitHeight + 14
                    radius: 10
                    color: Qt.rgba(0.06, 0.11, 0.15, 0.90)
                    border.color: "#233c46"

                    ColumnLayout {
                        id: evCol
                        anchors.fill: parent
                        anchors.margins: 8
                        spacing: 3

                        RowLayout {
                            Layout.fillWidth: true
                            Rectangle {
                                implicitWidth: evBadge.implicitWidth + 12
                                implicitHeight: 18
                                radius: 5
                                color: Qt.rgba(drawer.eventColor(modelData.event_type).r,
                                               drawer.eventColor(modelData.event_type).g,
                                               drawer.eventColor(modelData.event_type).b, 0.16)
                                Text {
                                    id: evBadge
                                    anchors.centerIn: parent
                                    text: modelData.event_type || ""
                                    font.family: "monospace"
                                    font.pixelSize: 9
                                    color: drawer.eventColor(modelData.event_type)
                                }
                            }
                            Text {
                                visible: modelData.process_name !== undefined && modelData.process_name !== null && modelData.process_name !== ""
                                text: (modelData.process_name || "") + (modelData.target_pid ? (" (" + modelData.target_pid + ")") : "")
                                color: "#dff2f8"
                                font.pixelSize: 11
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                            }
                            Item {
                                visible: !(modelData.process_name !== undefined && modelData.process_name !== null && modelData.process_name !== "")
                                Layout.fillWidth: true
                            }
                            Text {
                                text: modelData.time_str || ""
                                font.family: "monospace"
                                font.pixelSize: 9
                                color: "#678893"
                            }
                        }

                        Text {
                            visible: modelData.details !== undefined && modelData.details !== null && modelData.details !== ""
                            Layout.fillWidth: true
                            text: modelData.details || ""
                            color: "#9bb8c2"
                            font.pixelSize: 11
                            wrapMode: Text.WordWrap
                            textFormat: Text.PlainText
                        }
                    }
                }

                Text {
                    anchors.centerIn: parent
                    width: parent.width - 24
                    visible: daemon.events.length === 0
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    color: "#7898a5"
                    font.pixelSize: 12
                    text: qsTr("No guard or DLP events recorded yet.\nState transitions, Freeze/Thaw actions and DLP redactions appear here.")
                }
            }
        }
    }
}

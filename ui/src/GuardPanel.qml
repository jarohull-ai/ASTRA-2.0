import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

// SEED-SAC Workload Guard panel — same glass language as TelemetryTile.
Rectangle {
    id: panel
    property var g: ({})
    property bool connected: false
    property color accent: "#31f7a5"
    property real glass: 0.83

    readonly property string guardState: g.state || "green"
    readonly property bool autoFreeze: g.auto_freeze === true
    readonly property var frozenList: g.frozen || []
    readonly property var pendingList: g.pending || []
    readonly property var topList: (g.top_processes || []).slice(0, 5)
    readonly property var suggested: g.suggested || null

    readonly property color stateColor: !connected ? "#6b7683"
        : guardState === "red" ? "#ff6b6b"
        : guardState === "yellow" ? "#ffbb66" : "#6be38b"

    radius: 18
    color: Qt.rgba(0.03, 0.05, 0.07, Math.min(0.92, glass * 0.65 + 0.06))
    border.color: Qt.rgba(1, 1, 1, 0.10)
    border.width: 1
    clip: true

    function fmt(v, p) {
        void i18n.language
        return v === undefined ? "—" : Number(v).toLocaleString(Qt.locale(), "f", p)
    }

    function actionLabel(kind) {
        void i18n.language
        if (kind === "freeze") return qsTr("FREEZE")
        if (kind === "thaw") return qsTr("THAW")
        if (kind === "kill") return qsTr("KILL")
        return String(kind || "").toUpperCase()
    }

    Rectangle {
        anchors.fill: parent
        radius: parent.radius
        gradient: Gradient {
            GradientStop { position: 0; color: Qt.rgba(1, 1, 1, 0.045) }
            GradientStop { position: 0.45; color: Qt.rgba(1, 1, 1, 0.0) }
            GradientStop { position: 1; color: Qt.rgba(0, 0, 0, 0.08) }
        }
    }

    Rectangle {
        x: 22
        y: 0
        width: parent.width - 44
        height: 1
        color: Qt.rgba(0.8, 1, 1, 0.25)
    }

    Rectangle {
        x: 22
        y: 0
        width: 42
        height: 2
        color: panel.stateColor
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 22
        anchors.rightMargin: 22
        anchors.topMargin: 16
        anchors.bottomMargin: 14
        spacing: 22

        // Left: identity, state, Auto-Freeze toggle, Thaw All
        ColumnLayout {
            spacing: 6
            Layout.preferredWidth: 235
            Layout.fillHeight: true

            RowLayout {
                spacing: 8
                Text {
                    text: "Σ"
                    color: panel.accent
                    font.family: "monospace"
                    font.pixelSize: 12
                }
                Text {
                    text: "SEED-SAC GUARD"
                    color: "#b4ced5"
                    font.pixelSize: 13
                    font.letterSpacing: 1
                }
                Rectangle {
                    width: 6
                    height: 6
                    radius: 3
                    color: panel.stateColor
                }
            }

            RowLayout {
                spacing: 8
                Rectangle {
                    implicitWidth: guardBadgeText.implicitWidth + 20
                    implicitHeight: 22
                    radius: 11
                    color: Qt.rgba(panel.stateColor.r, panel.stateColor.g, panel.stateColor.b, 0.14)
                    border.color: Qt.rgba(panel.stateColor.r, panel.stateColor.g, panel.stateColor.b, 0.45)
                    Text {
                        id: guardBadgeText
                        anchors.centerIn: parent
                        color: panel.stateColor
                        font.pixelSize: 10
                        font.letterSpacing: 1
                        text: !panel.connected ? qsTr("OFFLINE")
                            : panel.guardState === "red" ? qsTr("RED · PRESSURE")
                            : panel.guardState === "yellow" ? qsTr("YELLOW · WARN")
                            : qsTr("GREEN · NOMINAL")
                    }
                }

                Text {
                    visible: panel.frozenList.length > 0
                    text: qsTr("%1 frozen").arg(panel.frozenList.length)
                    color: "#ffbb66"
                    font.family: "monospace"
                    font.pixelSize: 10
                }
            }

            RowLayout {
                spacing: 6
                Switch {
                    id: autoFreezeSwitch
                    enabled: panel.connected
                    checked: panel.autoFreeze
                    Material.accent: panel.autoFreeze ? "#ff9f43" : panel.accent
                    onToggled: daemon.setAutoFreeze(checked)
                }
                ColumnLayout {
                    spacing: 1
                    Text {
                        text: qsTr("Auto-Freeze")
                        color: "#e6f5fa"
                        font.pixelSize: 12
                    }
                    Text {
                        text: panel.autoFreeze
                            ? qsTr("SIGSTOP on RED active")
                            : qsTr("Observe only · manual actions")
                        color: panel.autoFreeze ? "#ffbb66" : "#7898a5"
                        font.pixelSize: 10
                    }
                }
            }

            Item { Layout.fillHeight: true }

            // Native /run/user/$UID tmpfs Runtime Guard
            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                property var rg: daemon.runtimeGuard || ({})
                property int rgPct: rg.used_pct !== undefined ? Number(rg.used_pct) : 0
                property int rgDeleted: rg.deleted_count !== undefined ? Number(rg.deleted_count) : 0
                property string rgStatus: rg.status || "GREEN"

                Rectangle {
                    width: 10
                    height: 10
                    radius: 2
                    color: !panel.connected ? "#6b7683"
                        : parent.rgStatus === "RED" ? "#ff6b6b"
                        : parent.rgStatus === "YELLOW" ? "#ffbb66" : "#6be38b"
                }

                Text {
                    Layout.fillWidth: true
                    text: parent.rgDeleted > 0
                        ? qsTr("tmpfs %1% · %2 leak").arg(parent.rgPct).arg(parent.rgDeleted)
                        : qsTr("/run/user %1%").arg(parent.rgPct)
                    color: parent.rgStatus === "RED" ? "#ff6b6b"
                        : parent.rgStatus === "YELLOW" ? "#ffbb66" : "#a8c7d1"
                    font.family: "monospace"
                    font.pixelSize: 10
                    elide: Text.ElideRight
                }

                Button {
                    enabled: panel.connected
                    text: qsTr("Clean")
                    topInset: 0
                    bottomInset: 0
                    leftPadding: 8
                    rightPadding: 8
                    topPadding: 3
                    bottomPadding: 3
                    implicitHeight: 24
                    font.pixelSize: 10
                    onClicked: daemon.cleanRuntime()
                }
            }

            Button {
                visible: panel.frozenList.length > 0
                text: qsTr("Thaw all (%1)").arg(panel.frozenList.length)
                topInset: 0
                bottomInset: 0
                topPadding: 5
                bottomPadding: 5
                implicitHeight: 30
                onClicked: daemon.thawAll()
            }

            Text {
                visible: panel.frozenList.length === 0
                text: panel.suggested
                    ? qsTr("Suggested: Freeze %1 (PID %2)")
                          .arg(panel.suggested.name)
                          .arg(panel.suggested.pid)
                    : qsTr("pidfd identity-bound · Thaw-on-Exit")
                color: panel.suggested ? "#ff9b8a" : "#5e7f8a"
                font.pixelSize: 10
                elide: Text.ElideRight
                Layout.fillWidth: true
            }
        }

        // Right: Two-step confirmation banner + Top Processes table
        ColumnLayout {
            spacing: 6
            Layout.fillWidth: true
            Layout.fillHeight: true

            // Pending 2-step confirmation bar
            Repeater {
                model: panel.pendingList
                Rectangle {
                    required property var modelData
                    Layout.fillWidth: true
                    implicitHeight: 36
                    radius: 10
                    color: Qt.rgba(1.0, 0.42, 0.42, 0.14)
                    border.color: Qt.rgba(1.0, 0.42, 0.42, 0.50)

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 12
                        anchors.rightMargin: 8
                        spacing: 10

                        Text {
                            Layout.fillWidth: true
                            elide: Text.ElideRight
                            color: "#ffd6d6"
                            font.pixelSize: 11
                            text: qsTr("Confirm %1 on %2 (PID %3) · %4 s")
                                .arg(panel.actionLabel(modelData.kind))
                                .arg(modelData.name)
                                .arg(modelData.pid)
                                .arg(modelData.expires_in_secs)
                        }

                        Button {
                            text: qsTr("Confirm")
                            topInset: 0
                            bottomInset: 0
                            topPadding: 4
                            bottomPadding: 4
                            leftPadding: 12
                            rightPadding: 12
                            implicitHeight: 26
                            highlighted: true
                            Material.accent: "#ff6b6b"
                            onClicked: daemon.confirmAction(modelData.confirm_id)
                        }

                        ToolButton {
                            text: qsTr("Cancel")
                            implicitHeight: 26
                            onClicked: daemon.cancelAction(modelData.confirm_id)
                        }
                    }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                Text {
                    text: qsTr("TOP PROCESSES (BY RAM)")
                    font.family: "monospace"
                    font.pixelSize: 9
                    font.letterSpacing: 1
                    color: "#52737e"
                }
                Item { Layout.fillWidth: true }
                Text {
                    text: qsTr("PID · RSS · ACTION")
                    font.family: "monospace"
                    font.pixelSize: 9
                    font.letterSpacing: 1
                    color: "#52737e"
                }
            }

            Repeater {
                model: panel.topList
                RowLayout {
                    required property var modelData
                    Layout.fillWidth: true
                    spacing: 10

                    Text {
                        text: modelData.name
                        color: modelData.frozen ? "#ffbb66" : "#dff2f8"
                        font.pixelSize: 12
                        elide: Text.ElideRight
                        Layout.fillWidth: true
                        textFormat: Text.PlainText
                    }

                    Text {
                        text: "PID " + modelData.pid
                        color: "#7898a5"
                        font.family: "monospace"
                        font.pixelSize: 10
                        Layout.preferredWidth: 82
                    }

                    Text {
                        text: panel.fmt(modelData.rss_mb, 0) + " MiB"
                        color: "#b4ced5"
                        font.family: "monospace"
                        font.pixelSize: 11
                        horizontalAlignment: Text.AlignRight
                        Layout.preferredWidth: 74
                    }

                    Text {
                        visible: panel.width > 920
                        text: modelData.delta_mb_s > 0.5
                            ? ("+" + panel.fmt(modelData.delta_mb_s, 1) + "/s")
                            : "—"
                        color: modelData.delta_mb_s > 50 ? "#ff9b8a" : "#5e7f8a"
                        font.family: "monospace"
                        font.pixelSize: 10
                        horizontalAlignment: Text.AlignRight
                        Layout.preferredWidth: 68
                    }

                    // Fixed-width action column so PID / RSS / delta align identically on every row.
                    Item {
                        Layout.preferredWidth: 132
                        implicitHeight: 24

                        Rectangle {
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            visible: modelData.immune === true
                            implicitWidth: immuneLbl.implicitWidth + 14
                            implicitHeight: 20
                            radius: 6
                            color: Qt.rgba(0.42, 0.54, 0.60, 0.16)
                            border.color: Qt.rgba(0.42, 0.54, 0.60, 0.35)
                            Text {
                                id: immuneLbl
                                anchors.centerIn: parent
                                text: qsTr("IMMUNE")
                                font.family: "monospace"
                                font.pixelSize: 9
                                color: "#8ca6b0"
                            }
                        }

                        RowLayout {
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            visible: modelData.immune !== true
                            spacing: 4

                            ToolButton {
                                visible: modelData.frozen === true
                                text: qsTr("Thaw")
                                font.pixelSize: 10
                                implicitHeight: 24
                                onClicked: daemon.requestAction("thaw", modelData.pid)
                            }

                            ToolButton {
                                visible: modelData.frozen !== true
                                text: qsTr("Freeze")
                                font.pixelSize: 10
                                implicitHeight: 24
                                onClicked: daemon.requestAction("freeze", modelData.pid)
                            }

                            ToolButton {
                                text: qsTr("Kill")
                                font.pixelSize: 10
                                implicitHeight: 24
                                onClicked: daemon.requestAction("kill", modelData.pid)
                            }
                        }
                    }
                }
            }

            Text {
                visible: panel.topList.length === 0
                text: panel.connected
                    ? qsTr("Collecting process telemetry…")
                    : qsTr("Start astrad daemon to enable SEED-SAC guard")
                color: "#7898a5"
                font.pixelSize: 11
            }
        }
    }
}

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// JFP PARADOX strip — backed directly by Rust `jfp-paradox-core` inside `astrad`.
Rectangle {
    id: panel
    property var s: ({})
    property var chainCheck: ({})
    property color accent: "#31f7a5"
    property real glass: 0.83

    readonly property bool ready: s.ready === true
    readonly property color healthColor: "#6be38b"
    readonly property color latencyColor: "#4fc3ff"
    readonly property real latencyCeiling: {
        var l = s.latency_history || []
        var m = 0
        for (var i = 0; i < l.length; i++)
            m = Math.max(m, l[i])
        return Math.max(50, Math.ceil(m * 1.2 / 10) * 10)
    }
    readonly property color stateColor: !ready ? "#6b7683"
        : s.state === "critical" ? "#ff6b6b"
        : s.state === "degraded" ? "#ffbb66" : accent

    radius: 18
    color: Qt.rgba(0.03, 0.05, 0.07, Math.min(0.92, glass * 0.65 + 0.06))
    border.color: Qt.rgba(1, 1, 1, 0.10)
    border.width: 1
    clip: true

    function fmt(v, p) {
        void i18n.language
        return (v === undefined || v === null) ? "—" : Number(v).toLocaleString(Qt.locale(), "f", p)
    }

    function breachLabel(code) {
        void i18n.language
        if (code === "latency_critical") return qsTr("critical latency")
        if (code === "latency_high") return qsTr("high latency")
        if (code === "packet_loss_critical") return qsTr("critical packet loss")
        if (code === "packet_loss_high") return qsTr("packet loss")
        if (code === "jitter_critical") return qsTr("critical jitter")
        if (code === "jitter_high") return qsTr("high jitter")
        if (code === "bandwidth_critical") return qsTr("link saturation")
        if (code === "sensor_health") return qsTr("probe unreachable")
        return code
    }

    function formatBreaches(list) {
        if (!list || !list.length)
            return ""
        var out = []
        for (var i = 0; i < list.length; i++)
            out.push(breachLabel(list[i]))
        return out.join(", ")
    }

    function supervisorLine() {
        void i18n.language
        if (!panel.ready)
            return ""
        if (panel.s.action) {
            var approved = panel.s.governor_approved && panel.s.supervisor_approved
            if (!approved) {
                return qsTr("Supervisor %1 → %2 · blocked by %3")
                    .arg(panel.s.level)
                    .arg(panel.s.action)
                    .arg(panel.s.approval_reason || qsTr("policy gate"))
            }
            var streakTxt = panel.s.armed
                ? qsTr("streak %1/3 — armed").arg(panel.s.streak)
                : qsTr("streak %1/3").arg(panel.s.streak)
            return qsTr("Supervisor %1 → %2 · %3 · not executed (dry run)")
                .arg(panel.s.level)
                .arg(panel.s.action)
                .arg(streakTxt)
        }
        return qsTr("Supervisor: no recommendation · g(s,hₙ₊₁) = %1 · trend %2")
            .arg(panel.fmt(panel.s.gradient, 2))
            .arg(panel.fmt(panel.s.latency_trend, 2))
    }

    Rectangle {
        anchors.fill: parent
        radius: parent.radius
        gradient: Gradient {
            GradientStop { position: 0; color: "#15bce4ed" }
            GradientStop { position: 0.48; color: "#027cabb5" }
            GradientStop { position: 1; color: "#0a000000" }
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

        // Identity + score
        ColumnLayout {
            spacing: 2
            Layout.preferredWidth: 190
            Layout.fillHeight: true

            RowLayout {
                spacing: 8
                Text {
                    text: "Π"
                    color: panel.accent
                    font.family: "monospace"
                    font.pixelSize: 12
                }
                Text {
                    text: "JFP PARADOX"
                    color: "#b4ced5"
                    font.pixelSize: 13
                    font.letterSpacing: 1
                }
                Rectangle {
                    width: 5
                    height: 5
                    radius: 3
                    color: panel.stateColor
                }
            }

            Text {
                text: qsTr("Rust core · dry run")
                color: "#7898a5"
                font.pixelSize: 10
                font.letterSpacing: 0.6
            }

            Item { Layout.fillHeight: true }

            RowLayout {
                spacing: 6
                Text {
                    text: panel.ready ? panel.fmt(panel.s.score, 0) : "—"
                    font.pixelSize: 38
                    font.weight: Font.Light
                    font.letterSpacing: -2
                    color: "#effaff"
                }
                Text {
                    text: "/100"
                    font.pixelSize: 13
                    color: panel.accent
                    Layout.alignment: Qt.AlignBottom
                    Layout.bottomMargin: 7
                }
            }
        }

        // Status + metrics
        ColumnLayout {
            spacing: 6
            Layout.fillWidth: true
            Layout.fillHeight: true

            RowLayout {
                spacing: 10
                Rectangle {
                    implicitWidth: stateText.implicitWidth + 22
                    implicitHeight: 22
                    radius: 11
                    color: Qt.rgba(panel.stateColor.r, panel.stateColor.g, panel.stateColor.b, 0.12)
                    border.color: Qt.rgba(panel.stateColor.r, panel.stateColor.g, panel.stateColor.b, 0.45)
                    Text {
                        id: stateText
                        anchors.centerIn: parent
                        color: panel.stateColor
                        font.pixelSize: 10
                        font.letterSpacing: 1
                        text: !panel.ready ? qsTr("MEASURING…")
                            : panel.s.state === "critical" ? qsTr("CRITICAL")
                            : panel.s.state === "degraded" ? qsTr("DEGRADED")
                            : qsTr("HEALTHY")
                    }
                }

                Text {
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                    color: "#8ca6b0"
                    font.pixelSize: 11
                    textFormat: Text.PlainText
                    text: !panel.ready
                        ? qsTr("Probe → %1").arg(panel.s.target || "")
                        : (panel.s.breached && panel.s.breached.length
                            ? qsTr("Thresholds: %1").arg(panel.formatBreaches(panel.s.breached))
                            : qsTr("All Governor thresholds within limits"))
                }
            }

            GridLayout {
                columns: 5
                columnSpacing: 18
                rowSpacing: 0
                Layout.fillWidth: true

                Repeater {
                    model: [
                        { k: qsTr("ICMP"), v: panel.fmt(panel.s.latency_ms, 1), u: "ms" },
                        { k: qsTr("TCP"), v: panel.fmt(panel.s.tcp_latency_ms, 1), u: panel.s.tcp_latency_ms !== undefined && panel.s.tcp_latency_ms !== null ? "ms" : "" },
                        { k: qsTr("LOSS"), v: panel.fmt(panel.s.loss_pct, 1), u: "%" },
                        { k: qsTr("JITTER"), v: panel.fmt(panel.s.jitter_ms, 1), u: "ms" },
                        { k: qsTr("BANDWIDTH"), v: panel.s.link_known ? panel.fmt(panel.s.bandwidth_pct, 0) : "—", u: panel.s.link_known ? "%" : "" }
                    ]
                    ColumnLayout {
                        required property var modelData
                        spacing: 0
                        Text {
                            text: modelData.k
                            font.family: "monospace"
                            font.pixelSize: 9
                            font.letterSpacing: 1
                            color: "#52737e"
                        }
                        RowLayout {
                            spacing: 3
                            Text {
                                text: panel.ready ? modelData.v : "—"
                                font.pixelSize: 19
                                font.weight: Font.Light
                                color: "#effaff"
                            }
                            Text {
                                text: panel.ready ? modelData.u : ""
                                font.pixelSize: 10
                                color: panel.accent
                                Layout.alignment: Qt.AlignBottom
                                Layout.bottomMargin: 3
                            }
                        }
                    }
                }
            }

            Text {
                Layout.fillWidth: true
                elide: Text.ElideRight
                font.pixelSize: 11
                textFormat: Text.PlainText
                color: panel.s.action
                    ? (panel.s.armed ? "#ff9b8a" : (panel.s.governor_approved && panel.s.supervisor_approved ? "#ffcf8a" : "#8ca6b0"))
                    : "#6f8f99"
                text: panel.supervisorLine()
            }
        }

        // Health & latency history + clickable SHA-256 verify badge
        ColumnLayout {
            spacing: 4
            Layout.preferredWidth: Math.min(340, panel.width * 0.3)
            Layout.fillHeight: true
            visible: panel.width > 760

            Canvas {
                id: graph
                Layout.fillWidth: true
                Layout.fillHeight: true
                property var samples: panel.s.history || []
                property var lat: panel.s.latency_history || []
                onSamplesChanged: requestPaint()
                onWidthChanged: requestPaint()
                onHeightChanged: requestPaint()
                onPaint: {
                    var c = getContext("2d")
                    c.reset()
                    c.strokeStyle = "#143641"
                    c.lineWidth = 1
                    for (var j = 0; j < 3; j++) {
                        var y = 4 + j * (height - 8) / 2
                        c.beginPath()
                        c.moveTo(0, y)
                        c.lineTo(width, y)
                        c.stroke()
                    }
                    for (var k = 0; k < 7; k++) {
                        var x = k * width / 6
                        c.beginPath()
                        c.moveTo(x, 0)
                        c.lineTo(x, height)
                        c.stroke()
                    }
                    var w = width
                    var h = height
                    function draw(data, ceiling, col, fill) {
                        if (data.length < 2)
                            return
                        var step = w / 89
                        var first = w - (data.length - 1) * step
                        function yy(v) {
                            return h - 4 - Math.min(1, Math.max(0, v / ceiling)) * (h - 8)
                        }
                        if (fill) {
                            c.beginPath()
                            c.moveTo(first, h)
                            for (var i = 0; i < data.length; i++)
                                c.lineTo(first + i * step, yy(data[i]))
                            c.lineTo(w, h)
                            c.closePath()
                            var g = c.createLinearGradient(0, 0, 0, h)
                            g.addColorStop(0, Qt.rgba(col.r, col.g, col.b, 0.25))
                            g.addColorStop(1, Qt.rgba(col.r, col.g, col.b, 0))
                            c.fillStyle = g
                            c.fill()
                        }
                        c.beginPath()
                        for (var n = 0; n < data.length; n++) {
                            var px = first + n * step
                            var py = yy(data[n])
                            if (n === 0)
                                c.moveTo(px, py)
                            else
                                c.lineTo(px, py)
                        }
                        c.strokeStyle = col
                        c.lineWidth = 1.8
                        c.stroke()
                        c.beginPath()
                        c.arc(w - 2, yy(data[data.length - 1]), 3, 0, Math.PI * 2)
                        c.fillStyle = col
                        c.fill()
                    }
                    draw(lat, panel.latencyCeiling, panel.latencyColor, false)
                    draw(samples, 100, panel.healthColor, true)
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Text {
                    text: "● " + qsTr("HEALTH")
                    font.family: "monospace"
                    font.pixelSize: 9
                    font.letterSpacing: 1
                    color: panel.healthColor
                }
                Text {
                    text: "● " + qsTr("LATENCY") + " ≤ " + Math.round(panel.latencyCeiling) + " ms"
                    font.family: "monospace"
                    font.pixelSize: 9
                    font.letterSpacing: 1
                    color: panel.latencyColor
                }
                Item { Layout.fillWidth: true }
                Rectangle {
                    implicitWidth: proofTxt.implicitWidth + 14
                    implicitHeight: 18
                    radius: 6
                    color: panel.chainCheck.checked
                        ? (panel.chainCheck.valid ? Qt.rgba(0.42, 0.89, 0.55, 0.16) : Qt.rgba(1.0, 0.42, 0.42, 0.22))
                        : Qt.rgba(panel.accent.r, panel.accent.g, panel.accent.b, 0.10)
                    border.color: panel.chainCheck.checked
                        ? (panel.chainCheck.valid ? "#6be38b" : "#ff6b6b")
                        : Qt.rgba(panel.accent.r, panel.accent.g, panel.accent.b, 0.35)

                    Text {
                        id: proofTxt
                        anchors.centerIn: parent
                        text: (panel.chainCheck.checked ? (panel.chainCheck.valid ? "✓ " : "✗ ") : "")
                              + qsTr("PROOF #%1").arg(panel.s.proof_entries || 0)
                        font.family: "monospace"
                        font.pixelSize: 9
                        color: panel.chainCheck.checked
                            ? (panel.chainCheck.valid ? "#6be38b" : "#ff6b6b")
                            : panel.accent
                    }

                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        hoverEnabled: true
                        onClicked: daemon.verifyChain()
                        ToolTip.visible: containsMouse
                        ToolTip.text: qsTr("Click to verify SHA-256 chain: %1").arg(panel.s.proof_path || "")
                    }
                }
            }
        }
    }
}

#include "daemonclient.h"

#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QLocale>
#include <QRegularExpression>
#include <algorithm>
#include <unistd.h>

static const QStringList kValidTiles{"cpu", "memory", "gpu", "thermal", "disk", "network"};

static QByteArray readFileBytes(const QString &path) {
    QFile f(path);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
}

static QString fmtNum(double n, int precision = 1) {
    return QLocale().toString(n, 'f', precision);
}

QString DaemonClient::defaultSocketPath() {
    const QString envOverride = qEnvironmentVariable("ASTRA_SOCKET").trimmed();
    if (!envOverride.isEmpty())
        return envOverride;
    const QString runtime = qEnvironmentVariable("XDG_RUNTIME_DIR").trimmed();
    if (!runtime.isEmpty())
        return runtime + "/astra.sock";
    return QString("/tmp/astra-%1.sock").arg(static_cast<unsigned long>(::getuid()));
}

DaemonClient::DaemonClient(QObject *parent, const QString &socketPath, const QString &themeFile,
                           bool autoConnect)
    : QObject(parent),
      m_settings("astra2", "astra2"),
      m_socketPath(socketPath.isEmpty() ? defaultSocketPath() : socketPath),
      m_themeFile(themeFile.isEmpty()
                      ? QDir::homePath() + "/.local/state/omarchy/current/theme/colors.toml"
                      : themeFile) {
    m_order = m_settings.value("tiles", kValidTiles).toStringList();
    for (auto it = m_order.begin(); it != m_order.end();) {
        if (!kValidTiles.contains(*it))
            it = m_order.erase(it);
        else
            ++it;
    }
    m_order.removeDuplicates();
    m_glass = std::clamp(m_settings.value("glass", 0.42).toDouble(), 0.05, 0.96);
    m_palette = m_settings.value("palette", "omarchy").toString();

    m_guard = {
        {"state", "green"},
        {"auto_freeze", false},
        {"frozen", QVariantList{}},
        {"pending", QVariantList{}},
        {"top_processes", QVariantList{}},
    };
    m_paradox = {
        {"ready", false},
        {"target", "8.8.8.8"},
        {"history", QVariantList{}},
        {"latency_history", QVariantList{}},
    };
    m_l1 = {{"enabled", false}, {"endpoint", ""}, {"model", ""}};
    m_chainCheck = {{"checked", false}, {"valid", true}, {"entries", 0}, {"error", ""}};

    m_themeDebounce.setSingleShot(true);
    m_themeDebounce.setInterval(80);
    connect(&m_themeWatcher, &QFileSystemWatcher::fileChanged, this, [this] { m_themeDebounce.start(); });
    connect(&m_themeWatcher, &QFileSystemWatcher::directoryChanged, this, [this] { m_themeDebounce.start(); });
    connect(&m_themeDebounce, &QTimer::timeout, this, &DaemonClient::reloadTheme);
    reloadTheme();

    m_noticeTimer.setSingleShot(true);
    m_noticeTimer.setInterval(6000);
    connect(&m_noticeTimer, &QTimer::timeout, this, &DaemonClient::clearNotice);

    m_reconnectTimer.setSingleShot(true);
    m_reconnectTimer.setInterval(2000);
    connect(&m_reconnectTimer, &QTimer::timeout, this, &DaemonClient::connectToDaemon);

    connect(&m_socket, &QLocalSocket::connected, this, [this] {
        m_connected = true;
        m_rxBuf.clear();
        emit connectionChanged();
        sendCommand("subscribe", {{"cmd", "subscribe"}});
    });
    connect(&m_socket, &QLocalSocket::disconnected, this, [this] {
        if (m_connected) {
            m_connected = false;
            emit connectionChanged();
        }
        m_pendingTags.clear();
        m_reconnectTimer.start();
    });
    connect(&m_socket, &QLocalSocket::errorOccurred, this, [this](QLocalSocket::LocalSocketError) {
        if (m_connected) {
            m_connected = false;
            emit connectionChanged();
        }
        if (!m_reconnectTimer.isActive())
            m_reconnectTimer.start();
    });
    connect(&m_socket, &QLocalSocket::readyRead, this, &DaemonClient::onReadyRead);

    // Populate empty placeholder cards immediately before the first snapshot arrives.
    rebuildCards(false);

    if (autoConnect)
        connectToDaemon();
}

DaemonClient::~DaemonClient() {
    m_reconnectTimer.stop();
    m_themeDebounce.stop();
    m_noticeTimer.stop();
    m_socket.disconnect(this);
    m_socket.abort();
}

void DaemonClient::connectToDaemon() {
    if (m_socket.state() == QLocalSocket::ConnectedState ||
        m_socket.state() == QLocalSocket::ConnectingState) {
        return;
    }
    m_socket.connectToServer(m_socketPath);
}

void DaemonClient::sendCommand(const QString &tag, const QJsonObject &cmd) {
    if (m_socket.state() != QLocalSocket::ConnectedState) {
        setNotice(tr("Not connected to astrad daemon"), true);
        return;
    }
    QJsonObject obj = cmd;
    const qint64 id = m_nextCmdId++;
    obj["id"] = id;
    m_pendingTags.insert(id, tag);
    const QByteArray wire = QJsonDocument(obj).toJson(QJsonDocument::Compact) + "\n";
    m_socket.write(wire);
    m_socket.flush();
}

void DaemonClient::onReadyRead() {
    m_rxBuf.append(m_socket.readAll());
    while (true) {
        const int nl = m_rxBuf.indexOf('\n');
        if (nl < 0)
            break;
        const QByteArray line = m_rxBuf.left(nl).trimmed();
        m_rxBuf.remove(0, nl + 1);
        if (line.isEmpty())
            continue;
        const QJsonDocument doc = QJsonDocument::fromJson(line);
        if (doc.isObject())
            handleMessage(doc.object());
    }
}

void DaemonClient::handleMessage(const QJsonObject &obj) {
    const QString type = obj.value("type").toString();
    if (type == "snapshot") {
        if (!m_paused)
            ingestSnapshot(obj, true);
        return;
    }
    if (type != "response")
        return;

    const qint64 id = obj.value("id").toInteger(-1);
    const QString tag = m_pendingTags.take(id);
    const bool ok = obj.value("ok").toBool();
    const QJsonValue resVal = obj.value("result");
    const QJsonObject res = resVal.toObject();

    if (!ok) {
        const QString err = obj.value("error").toString(tr("Command failed"));
        if (tag == "ask_l1") {
            m_l1Busy = false;
            m_l1Messages.append(QVariantMap{
                {"role", "error"},
                {"text", err},
                {"ts", QDateTime::currentDateTime().toString("HH:mm:ss")},
                {"dlp_redactions", 0},
                {"dlp_rules", QStringList{}},
            });
            emit l1Changed();
        }
        setNotice(err, true);
        return;
    }

    if (tag == "verify_chain") {
        m_chainCheck = {
            {"checked", true},
            {"valid", res.value("valid").toBool()},
            {"entries", res.value("entries").toInteger()},
            {"error", res.value("error").toString()},
        };
        emit chainCheckChanged();
        if (res.value("valid").toBool())
            setNotice(tr("SHA-256 proof chain verified (%1 entries)").arg(res.value("entries").toInteger()),
                      false);
        else
            setNotice(tr("Proof chain error: %1").arg(res.value("error").toString()), true);
    } else if (tag == "ask_l1") {
        m_l1Busy = false;
        QStringList rules;
        for (const auto &r : res.value("dlp_rules").toArray())
            rules << r.toString();
        m_l1Messages.append(QVariantMap{
            {"role", "assistant"},
            {"text", res.value("answer").toString()},
            {"model", res.value("model").toString()},
            {"dlp_redactions", res.value("dlp_redactions").toInt(0)},
            {"dlp_rules", rules},
            {"ts", QDateTime::currentDateTime().toString("HH:mm:ss")},
        });
        emit l1Changed();
    } else if (tag == "recent_events") {
        m_events.clear();
        for (const auto &item : resVal.toArray()) {
            const auto ev = item.toObject();
            const qint64 tsMs = ev.value("timestamp").toInteger(0);
            QVariantMap row = ev.toVariantMap();
            row["time_str"] =
                tsMs > 0 ? QDateTime::fromMSecsSinceEpoch(tsMs).toString("MM-dd HH:mm:ss") : QString();
            m_events.append(row);
        }
        emit eventsChanged();
    } else if (tag == "confirm_action") {
        setNotice(res.value("message").toString(tr("Action executed")), false);
    } else if (tag == "thaw_all") {
        setNotice(tr("Resumed %1 frozen process(es)").arg(res.value("thawed").toInteger()), false);
    } else if (tag == "clean_runtime") {
        setNotice(tr("Runtime cleaned: freed %1 MB (closed %2 process(es))")
                      .arg(res.value("freed_mb").toInteger())
                      .arg(res.value("killed").toInteger()),
                  false);
    } else if (tag == "set_auto_freeze") {
        const bool enabled = res.value("auto_freeze").toBool();
        setNotice(enabled ? tr("Auto-Freeze ENABLED (SIGSTOP on RED)")
                          : tr("Auto-Freeze OFF (safe observe mode)"),
                  false);
    } else if (tag == "set_paradox_target") {
        setNotice(tr("Paradox target updated: %1").arg(res.value("target").toString()), false);
    }
}

void DaemonClient::ingestSnapshot(const QJsonObject &snap, bool appendHistory) {
    m_hasSnapshot = true;
    m_lastSystem = snap.value("system").toObject();
    m_guard = snap.value("guard").toObject().toVariantMap();
    if (snap.contains("runtime_guard"))
        m_runtimeGuard = snap.value("runtime_guard").toObject().toVariantMap();
    m_paradox = snap.value("paradox").toObject().toVariantMap();
    if (snap.contains("l1"))
        m_l1 = snap.value("l1").toObject().toVariantMap();
    rebuildCards(appendHistory);
    emit changed();
}

void DaemonClient::setPaused(bool p) {
    if (m_paused == p)
        return;
    m_paused = p;
    emit changed();
}

void DaemonClient::setGlass(double v) {
    m_glass = std::clamp(v, 0.05, 0.96);
    saveLayout();
}

void DaemonClient::setPalette(const QString &v) {
    m_palette = v;
    saveLayout();
    reloadTheme();
}

void DaemonClient::toggle(const QString &id) {
    if (m_order.contains(id))
        m_order.removeAll(id);
    else if (kValidTiles.contains(id))
        m_order.append(id);
    saveLayout();
}

void DaemonClient::move(const QString &id, int delta) {
    const int i = m_order.indexOf(id);
    const int j = i + delta;
    if (i >= 0 && j >= 0 && j < m_order.size()) {
        m_order.move(i, j);
        saveLayout();
    }
}

void DaemonClient::reset() {
    m_order = kValidTiles;
    m_glass = 0.42;
    m_palette = "omarchy";
    saveLayout();
    reloadTheme();
}

QVariantMap DaemonClient::card(const QString &id) const {
    for (const auto &v : m_cards) {
        const auto map = v.toMap();
        if (map.value("id") == id)
            return map;
    }
    return {};
}

void DaemonClient::retranslate() {
    rebuildCards(false);
    emit changed();
}

void DaemonClient::clearNotice() {
    if (m_notice.isEmpty())
        return;
    m_notice.clear();
    m_noticeError = false;
    emit noticeChanged();
}

void DaemonClient::setNotice(const QString &text, bool isError) {
    m_notice = text;
    m_noticeError = isError;
    emit noticeChanged();
    m_noticeTimer.start();
}

void DaemonClient::setAutoFreeze(bool enabled) {
    sendCommand("set_auto_freeze", {{"cmd", "set_auto_freeze"}, {"enabled", enabled}});
}

void DaemonClient::requestAction(const QString &kind, int pid) {
    sendCommand("request_action", {{"cmd", "request_action"}, {"kind", kind}, {"pid", pid}});
}

void DaemonClient::confirmAction(const QString &confirmId) {
    sendCommand("confirm_action", {{"cmd", "confirm_action"}, {"confirm_id", confirmId}});
}

void DaemonClient::cancelAction(const QString &confirmId) {
    sendCommand("cancel_action", {{"cmd", "cancel_action"}, {"confirm_id", confirmId}});
}

void DaemonClient::thawAll() {
    sendCommand("thaw_all", {{"cmd", "thaw_all"}});
}

void DaemonClient::cleanRuntime() {
    sendCommand("clean_runtime", {{"cmd", "clean_runtime"}});
}

void DaemonClient::setParadoxTarget(const QString &host) {
    sendCommand("set_paradox_target", {{"cmd", "set_paradox_target"}, {"target", host.trimmed()}});
}

void DaemonClient::verifyChain() {
    sendCommand("verify_chain", {{"cmd", "verify_chain"}});
}

void DaemonClient::askL1(const QString &prompt) {
    const QString trimmed = prompt.trimmed();
    if (trimmed.isEmpty() || m_l1Busy)
        return;
    m_l1Messages.append(QVariantMap{
        {"role", "user"},
        {"text", trimmed},
        {"ts", QDateTime::currentDateTime().toString("HH:mm:ss")},
        {"dlp_redactions", 0},
        {"dlp_rules", QStringList{}},
    });
    m_l1Busy = true;
    emit l1Changed();
    sendCommand("ask_l1", {{"cmd", "ask_l1"}, {"prompt", trimmed}});
    if (m_socket.state() != QLocalSocket::ConnectedState) {
        m_l1Busy = false;
        emit l1Changed();
    }
}

void DaemonClient::clearChat() {
    if (m_l1Messages.isEmpty())
        return;
    m_l1Messages.clear();
    emit l1Changed();
}

void DaemonClient::fetchEvents(int limit) {
    sendCommand("recent_events", {{"cmd", "recent_events"}, {"limit", std::clamp(limit, 1, 200)}});
}

void DaemonClient::saveLayout() {
    m_settings.setValue("tiles", m_order);
    m_settings.setValue("glass", m_glass);
    m_settings.setValue("palette", m_palette);
    m_settings.sync();
    emit layoutChanged();
}

void DaemonClient::reloadTheme() {
    const auto paths = m_themeWatcher.files() + m_themeWatcher.directories();
    if (!paths.isEmpty())
        m_themeWatcher.removePaths(paths);

    const QFileInfo fi(m_themeFile);
    const QString themeDir = fi.absolutePath();
    const QString parentDir = QFileInfo(themeDir).absolutePath();
    if (QFileInfo::exists(parentDir))
        m_themeWatcher.addPath(parentDir);
    if (QFileInfo::exists(themeDir))
        m_themeWatcher.addPath(themeDir);
    if (fi.exists())
        m_themeWatcher.addPath(m_themeFile);

    const QString theme = QString::fromUtf8(readFileBytes(m_themeFile));
    static const QRegularExpression accentRe("accent\\s*=\\s*\"(#[0-9a-fA-F]{6})\"");
    const auto match = accentRe.match(theme);
    m_omarchyAccent = match.hasMatch() ? match.captured(1) : QStringLiteral("#31f7a5");

    const QString nextColor =
        m_palette == "ice" ? QStringLiteral("#70ddff")
                           : (m_palette == "amber" ? QStringLiteral("#ffbb66") : m_omarchyAccent);
    if (nextColor != m_color) {
        m_color = nextColor;
        emit changed();
    }
}

void DaemonClient::putCard(const QString &id, const QString &label, const QString &value,
                           const QString &unit, const QString &detail, double level,
                           bool available, bool appendHistory) {
    auto &h = m_history[id];
    if (appendHistory && available) {
        h.append(level);
        while (h.size() > 90)
            h.removeFirst();
    }
    m_cards.append(QVariantMap{
        {"id", id},
        {"label", label},
        {"value", available ? value : QString::fromUtf8("—")},
        {"unit", available ? unit : QString()},
        {"detail", detail},
        {"level", level},
        {"available", available},
        {"history", h},
    });
}

void DaemonClient::rebuildCards(bool appendHistory) {
    m_cards.clear();
    if (!m_hasSnapshot) {
        const QString waiting = tr("Waiting for astrad daemon…");
        putCard("cpu", tr("Processor"), {}, {}, waiting, 0, false, false);
        putCard("memory", tr("Memory"), {}, {}, waiting, 0, false, false);
        putCard("gpu", tr("Graphics"), {}, {}, waiting, 0, false, false);
        putCard("thermal", tr("Thermals"), {}, {}, waiting, 0, false, false);
        putCard("disk", tr("Storage"), {}, {}, waiting, 0, false, false);
        putCard("network", tr("Network"), {}, {}, waiting, 0, false, false);
        return;
    }

    const auto &s = m_lastSystem;

    // CPU
    const double cpu = s.value("cpu_pct").toDouble(-1);
    const int cores = s.value("cpu_cores").toInt(0);
    putCard("cpu", tr("Processor"), fmtNum(cpu), "%",
            tr("%1 logical cores · 1 s sampling").arg(cores), cpu, cpu >= 0, appendHistory);

    // Memory
    const double ramTotal = s.value("ram_total_bytes").toDouble(0);
    const double ramUsed = s.value("ram_used_bytes").toDouble(0);
    const double ramAvail = s.value("ram_avail_bytes").toDouble(0);
    const double ramPct = ramTotal > 0 ? 100.0 * ramUsed / ramTotal : 0.0;
    putCard("memory", tr("Memory"), fmtNum(ramUsed / 1073741824.0), "GiB",
            tr("%1 GiB available / %2 GiB total")
                .arg(fmtNum(ramAvail / 1073741824.0), fmtNum(ramTotal / 1073741824.0)),
            ramPct, ramTotal > 0, appendHistory);

    // GPU + VRAM
    const bool gpuAvail = s.value("gpu_available").toBool(false);
    if (gpuAvail) {
        const double busy = s.value("gpu_busy_pct").toDouble(0);
        const QString card = s.value("gpu_card").toString("card0");
        const bool hasVram = !s.value("vram_used_bytes").isNull() &&
                             s.value("vram_total_bytes").toDouble(0) > 0;
        const QString detail =
            hasVram
                ? tr("%1 / %2 GiB VRAM · %3")
                      .arg(fmtNum(s.value("vram_used_bytes").toDouble() / 1073741824.0),
                           fmtNum(s.value("vram_total_bytes").toDouble() / 1073741824.0), card)
                : card + " · " + tr("GPU engine utilization");
        putCard("gpu", tr("Graphics"), fmtNum(busy, 0), "%", detail, busy, true, appendHistory);
    } else {
        putCard("gpu", tr("Graphics"), {}, {}, tr("GPU utilization unavailable from this driver"), 0,
                false, appendHistory);
    }

    // Thermals
    const bool hasTemp = !s.value("temp_c").isNull();
    const double temp = hasTemp ? s.value("temp_c").toDouble(-1) : -1;
    const QString sensor = s.value("temp_sensor").toString();
    putCard("thermal", tr("Thermals"), fmtNum(temp), QString::fromUtf8("°C"),
            hasTemp ? tr("CPU · highest sensor reading (%1)").arg(sensor)
                    : tr("CPU temperature sensor unavailable"),
            temp, hasTemp, appendHistory);

    // Storage + Disk I/O
    const double diskTotal = s.value("disk_total_bytes").toDouble(0);
    const double diskUsed = s.value("disk_used_bytes").toDouble(0);
    const double diskAvail = s.value("disk_avail_bytes").toDouble(0);
    const bool ioReady = s.value("disk_io_ready").toBool(false);
    const double ioMiBs = s.value("disk_io_mibs").toDouble(0);
    const QString diskDetail =
        ioReady
            ? tr("Root volume · %1 GiB free · I/O %2 MiB/s")
                  .arg(fmtNum(diskAvail / 1073741824.0, 0), fmtNum(ioMiBs, 1))
            : tr("Root volume · %1 GiB free").arg(fmtNum(diskAvail / 1073741824.0, 0));
    putCard("disk", tr("Storage"), fmtNum(diskUsed / 1073741824.0, 0), "GiB", diskDetail,
            ioReady ? ioMiBs : 0.0, diskTotal > 0, appendHistory);

    // Network
    const bool netReady = s.value("net_ready").toBool(false);
    const double down = s.value("net_down_mibs").toDouble(0);
    const double up = s.value("net_up_mibs").toDouble(0);
    QStringList ifaces;
    for (const auto &v : s.value("net_interfaces").toArray())
        ifaces << v.toString();
    putCard("network", tr("Network"), fmtNum(down, 2), "MiB/s",
            ifaces.isEmpty()
                ? tr("No active network interface")
                : tr("↑ %1 MiB/s · %2").arg(fmtNum(up, 2), ifaces.join(", ")),
            down, netReady, appendHistory);
}

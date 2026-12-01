#include "paradox.h"

#include <QCryptographicHash>
#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QRegularExpression>
#include <QSettings>
#include <algorithm>
#include <cmath>

static QByteArray slurp(const QString &path) {
    QFile f(path);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
}

static double r3(double v) {
    return std::round(v * 1000.0) / 1000.0;
}

Paradox::Paradox(QObject *parent, QString path, bool autostart) : QObject(parent) {
    QSettings s("astramon", "astramon");
    const QString configured = s.value("paradox/target", "8.8.8.8").toString().trimmed();
    m_target = configured.isEmpty() ? QStringLiteral("8.8.8.8") : configured;
    tcpPort = std::clamp(s.value("paradox/tcpPort", 443).toInt(), 1, 65535);
    proofPath = path.isEmpty() ? QDir::homePath() + "/.local/state/astramon/paradox_proof.jsonl" : path;

    loadChainTip();

    snapshot = {
        {"ready", false},
        {"target", m_target},
        {"proof", proofPath},
        {"entries", counter},
        {"history", QVariantList{}},
        {"latencyHistory", QVariantList{}},
    };

    // Dedicated single-shot timers prevent double finishProbe() calls when a
    // timeout races with QTcpSocket::errorOccurred or a stalled ping process.
    tcpTimeout.setSingleShot(true);
    tcpTimeout.setInterval(1500);
    connect(&tcpTimeout, &QTimer::timeout, this, [this] {
        tcp.abort();
        completeTcp(false);
    });

    pingTimeout.setSingleShot(true);
    pingTimeout.setInterval(4500);
    connect(&pingTimeout, &QTimer::timeout, this, [this] {
        if (ping.state() != QProcess::NotRunning)
            ping.kill();
        pAvg = 0;
        pMdev = 0;
        pLoss = 100;
        completePing(false);
    });

    connect(&ping, &QProcess::finished, this, [this] {
        const bool ok = parsePing(QString::fromUtf8(ping.readAllStandardOutput()), pAvg, pMdev, pLoss);
        completePing(ok);
    });
    connect(&ping, &QProcess::errorOccurred, this, [this](QProcess::ProcessError e) {
        if (e == QProcess::FailedToStart) {
            pAvg = 0;
            pMdev = 0;
            pLoss = 100;
            completePing(false);
        }
    });

    connect(&tcp, &QTcpSocket::connected, this, [this] {
        tcp.abort();
        completeTcp(true);
    });
    connect(&tcp, &QTcpSocket::errorOccurred, this, [this] {
        if (probeActive && !tcpDone && tcp.state() != QAbstractSocket::ConnectedState) {
            tcp.abort();
            completeTcp(false);
        }
    });

    connect(&timer, &QTimer::timeout, this, &Paradox::probe);
    bwClock.start();

    if (autostart) {
        timer.start(5000);
        QTimer::singleShot(300, this, &Paradox::probe);
    }
}

Paradox::~Paradox() {
    timer.stop();
    tcpTimeout.stop();
    pingTimeout.stop();
    probeActive = false;
    tcp.abort();
    if (ping.state() != QProcess::NotRunning) {
        ping.kill();
        ping.waitForFinished(500);
    }
}

void Paradox::setPaused(bool p) {
    if (stopped == p)
        return;
    stopped = p;
    emit changed();
}

void Paradox::setTarget(const QString &host) {
    const QString cleaned = host.trimmed();
    // Allow hostnames and IPv4/IPv6 literals; reject whitespace or flag-like input.
    static const QRegularExpression valid("^[A-Za-z0-9][A-Za-z0-9._:-]{0,252}$");
    if (cleaned.isEmpty() || !valid.match(cleaned).hasMatch() || cleaned == m_target)
        return;

    m_target = cleaned;
    QSettings s("astramon", "astramon");
    s.setValue("paradox/target", m_target);
    s.sync();

    snapshot["target"] = m_target;
    emit changed();

    if (!stopped && !probeActive && timer.isActive())
        probe();
}

bool Paradox::parsePing(const QString &out, double &avg, double &mdev, double &loss) {
    static const QRegularExpression lossRe("([\\d.]+)% packet loss");
    const auto lm = lossRe.match(out);
    loss = lm.hasMatch() ? lm.captured(1).toDouble() : 100.0;

    static const QRegularExpression rttRe("= ([\\d.]+)/([\\d.]+)/([\\d.]+)/([\\d.]+) ms");
    const auto rm = rttRe.match(out);
    if (rm.hasMatch()) {
        avg = rm.captured(2).toDouble();
        mdev = rm.captured(4).toDouble();
    } else {
        avg = 0;
        mdev = 0;
    }
    return loss < 100.0 && rm.hasMatch();
}

void Paradox::probe() {
    if (stopped || probeActive)
        return;

    probeActive = true;
    pingDone = false;
    tcpDone = false;
    tcpOk = false;
    pingOk = false;
    pAvg = 0;
    pMdev = 0;
    pLoss = 100;

    // Pass "--" before target so a hostname can never be interpreted as a ping option.
    ping.start("ping", {"-n", "-q", "-c", "5", "-i", "0.2", "-W", "1", "--", m_target});
    pingTimeout.start();

    tcpClock.start();
    tcp.abort();
    tcp.connectToHost(m_target, quint16(tcpPort));
    tcpTimeout.start();
}

void Paradox::completePing(bool ok) {
    if (!probeActive || pingDone)
        return;
    pingTimeout.stop();
    pingDone = true;
    pingOk = ok;
    if (tcpDone)
        finishProbe();
}

void Paradox::completeTcp(bool ok) {
    if (!probeActive || tcpDone)
        return;
    tcpTimeout.stop();
    tcpDone = true;
    tcpOk = ok;
    if (pingDone)
        finishProbe();
}

void Paradox::finishProbe() {
    if (!probeActive)
        return;
    probeActive = false;

    NetMetrics m;
    m.ping = pingOk;
    m.tcp = tcpOk;
    m.latency = pAvg;
    m.loss = pLoss;
    m.jitter = pMdev;

    // Local interface & default route checks (no network traffic).
    quint64 bytes = 0;
    double linkMbps = 0;
    bool anyUp = false;
    QStringList up;

    for (const auto &line : slurp("/proc/net/dev").split('\n')) {
        const int pos = line.indexOf(':');
        if (pos < 0)
            continue;
        const QString name = QString::fromUtf8(line.left(pos)).trimmed();
        if (name == "lo")
            continue;
        if (slurp("/sys/class/net/" + name + "/operstate").trimmed() != "up")
            continue;
        anyUp = true;
        up << name;
        const auto parts = line.mid(pos + 1).simplified().split(' ');
        if (parts.size() > 8)
            bytes += parts[0].toULongLong() + parts[8].toULongLong();
        bool ok = false;
        const double sp = slurp("/sys/class/net/" + name + "/speed").trimmed().toDouble(&ok);
        if (ok && sp > 0)
            linkMbps += sp;
    }

    m.interfaces = anyUp;

    bool route = false;
    for (const auto &line : slurp("/proc/net/route").split('\n')) {
        const auto fields = line.simplified().split(' ');
        if (fields.size() > 2 && fields[1] == "00000000") {
            route = true;
            break;
        }
    }
    m.routes = route;

    const double secs = std::max(0.001, bwClock.restart() / 1000.0);
    if (lastBytes && bytes >= lastBytes && linkMbps > 0)
        m.bandwidth = std::clamp((bytes - lastBytes) * 8.0 / secs / 1e6 / linkMbps * 100.0, 0.0, 100.0);
    lastBytes = bytes;

    snapshot["linkKnown"] = linkMbps > 0;
    snapshot["interfaces"] = up.join(", ");
    ingest(m);
}

Verdict Paradox::evaluate(const NetMetrics &m) {
    Verdict v;
    if (!(m.ping && m.tcp && m.interfaces && m.routes)) {
        v.score = 0;
        v.critical = true;
        v.reason = "sensor_missing";
        v.breached = {"sensor_health"};
        return v;
    }

    double h = 100;
    if (m.latency >= 500) {
        v.breached << "latency_critical";
        h -= 55;
    } else if (m.latency >= 200) {
        v.breached << "latency_high";
        h -= 20;
    }

    if (m.loss >= 5) {
        v.breached << "packet_loss_critical";
        h -= 50;
    } else if (m.loss >= 1) {
        v.breached << "packet_loss_high";
        h -= 25;
    }

    if (m.jitter >= 100) {
        v.breached << "jitter_critical";
        h -= 30;
    } else if (m.jitter >= 30) {
        v.breached << "jitter_high";
        h -= 15;
    }

    if (m.bandwidth >= 95) {
        v.breached << "bandwidth_critical";
        h -= 20;
    }

    h = std::clamp(h, 0.0, 100.0);
    const bool hasCrit = std::any_of(v.breached.begin(), v.breached.end(),
                                     [](const QString &b) { return b.endsWith("_critical"); });
    v.critical = h < 50 || v.breached.size() >= 2 || hasCrit;
    v.reason = v.breached.isEmpty() ? "healthy" : v.breached.first();
    if (v.critical && v.reason.contains("critical"))
        v.reason = "critical_state";
    v.score = std::round(h * 100.0) / 100.0;
    return v;
}

Recommendation Paradox::recommend(const NetMetrics &m) {
    if (m.latency > 300 || m.loss > 3 || m.jitter > 80 || m.bandwidth > 90)
        return {"L3", "set_qdisc",
                QString("critical_state latency=%1ms loss=%2%").arg(m.latency).arg(m.loss), true};
    if (m.latency > 200 || m.loss > 1.5 || m.jitter > 50)
        return {"L2", "set_tcp_window",
                QString("high_degradation latency=%1ms jitter=%2ms").arg(m.latency).arg(m.jitter), true};
    return {};
}

double Paradox::gradient(const NetMetrics &c, const NetMetrics &n) {
    return r3((n.latency - c.latency) * 0.5 + (n.loss - c.loss) * 2.0 + (n.jitter - c.jitter) * 0.3);
}

void Paradox::ingest(const NetMetrics &m) {
    const Verdict v = evaluate(m);
    const Recommendation r = recommend(m);
    const double g = hasPrev ? gradient(prev, m) : 0;
    prev = m;
    hasPrev = true;

    streak = v.critical ? streak + 1 : 0;
    const QString st = v.critical ? "critical" : v.breached.isEmpty() ? "healthy" : "degraded";

    health.append(v.score);
    while (health.size() > 90)
        health.removeFirst();
    latencies.append(m.ping ? m.latency : 0.0);
    while (latencies.size() > 90)
        latencies.removeFirst();

    // Streak guard: action only arms after 3 consecutive critical states.
    const bool armed = streak >= 3;
    const QString action = r.valid ? r.name : QString();

    if (st != lastState || (!action.isEmpty() && streak == 3)) {
        appendProof({
            {"event", st != lastState ? "state_change" : "action_recommended"},
            {"ts", QDateTime::currentDateTimeUtc().toString(Qt::ISODate)},
            {"state", st},
            {"reason", v.reason},
            {"health_score", QString::number(v.score, 'f', 1)},
            {"latency_ms", QString::number(m.latency, 'f', 2)},
            {"packet_loss_pct", QString::number(m.loss, 'f', 1)},
            {"jitter_ms", QString::number(m.jitter, 'f', 2)},
            {"action", action.isEmpty() ? "none" : action},
            {"dry_run", true},
        });
        lastState = st;
    }

    snapshot["ready"] = true;
    snapshot["score"] = v.score;
    snapshot["state"] = st;
    snapshot["reason"] = v.reason;
    snapshot["breached"] = v.breached;
    snapshot["latency"] = m.latency;
    snapshot["loss"] = m.loss;
    snapshot["jitter"] = m.jitter;
    snapshot["bandwidth"] = m.bandwidth;
    snapshot["sensors"] = QVariantMap{
        {"ping", m.ping},
        {"tcp", m.tcp},
        {"interfaces", m.interfaces},
        {"routes", m.routes},
    };
    snapshot["gradient"] = g;
    snapshot["streak"] = streak;
    snapshot["armed"] = armed && r.valid;
    snapshot["level"] = r.valid ? r.level : "L0";
    snapshot["action"] = action;
    snapshot["actionReason"] = r.reason;
    snapshot["entries"] = counter;
    snapshot["history"] = health;
    snapshot["latencyHistory"] = latencies;
    snapshot["target"] = m_target;
    emit changed();
}

// SHA-256 hash chain, byte-compatible with `jfp-paradox verify-chain` (sorted keys, compact JSON, zero seed).
// Seek near the end of the file so startup stays O(1) even when the log grows to megabytes.
void Paradox::loadChainTip() {
    prevHash = QString(64, '0');
    counter = 0;
    lastState.clear();

    QFile f(proofPath);
    if (!f.open(QIODevice::ReadOnly))
        return;

    const qint64 size = f.size();
    if (size <= 0)
        return;

    // Read a tail chunk (doubling if needed for unusually long lines) and parse the last valid entry.
    qint64 window = 8192;
    while (true) {
        const qint64 offset = std::max<qint64>(0, size - window);
        f.seek(offset);
        const QByteArray chunk = f.read(size - offset);
        const auto lines = chunk.split('\n');
        // If we started mid-file, skip index 0 because it may be a truncated line.
        const int first = offset > 0 ? 1 : 0;
        for (int i = lines.size() - 1; i >= first; --i) {
            const QByteArray trimmed = lines[i].trimmed();
            if (trimmed.isEmpty())
                continue;
            const QJsonObject o = QJsonDocument::fromJson(trimmed).object();
            if (o.contains("entry_hash")) {
                prevHash = o["entry_hash"].toString();
                counter = o["counter"].toInteger() + 1;
                lastState = o["state"].toString();
                return;
            }
        }
        if (offset == 0)
            return;
        window *= 2;
    }
}

void Paradox::appendProof(QVariantMap record) {
    QDir().mkpath(QFileInfo(proofPath).path());
    record["counter"] = counter;
    record["prev_hash"] = prevHash;
    const QByteArray canon = QJsonDocument(QJsonObject::fromVariantMap(record)).toJson(QJsonDocument::Compact);
    QCryptographicHash h(QCryptographicHash::Sha256);
    h.addData(prevHash.toUtf8());
    h.addData(canon);
    const QString entry = QString::fromLatin1(h.result().toHex());
    record["entry_hash"] = entry;

    QFile f(proofPath);
    if (!f.open(QIODevice::Append))
        return;
    f.write(QJsonDocument(QJsonObject::fromVariantMap(record)).toJson(QJsonDocument::Compact) + "\n");
    prevHash = entry;
    counter++;
    snapshot["entries"] = counter;
}

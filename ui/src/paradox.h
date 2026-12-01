#pragma once

// JFP PARADOX network governance inside ASTRA.
// Governor / Supervisor rules mirror jfp-paradox v0.2.0 rust-core (lib.rs) 1:1.
// Observe-only (dry run): actions are recommended and proof-logged, never executed.

#include <QElapsedTimer>
#include <QObject>
#include <QProcess>
#include <QStringList>
#include <QTcpSocket>
#include <QTimer>
#include <QVariantList>
#include <QVariantMap>

struct NetMetrics {
    double latency = 0;
    double loss = 0;
    double jitter = 0;
    double bandwidth = 0;
    bool ping = true;
    bool tcp = true;
    bool interfaces = true;
    bool routes = true;
};

struct Verdict {
    double score = 0;
    bool critical = false;
    QString reason;
    QStringList breached;
};

struct Recommendation {
    QString level;
    QString name;
    QString reason;
    bool valid = false;
};

class Paradox : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap state READ state NOTIFY changed)
    Q_PROPERTY(bool paused READ paused WRITE setPaused NOTIFY changed)
    Q_PROPERTY(QString target READ target WRITE setTarget NOTIFY changed)

public:
    explicit Paradox(QObject *parent = nullptr, QString proofPath = {}, bool autostart = true);
    ~Paradox() override;

    QVariantMap state() const { return snapshot; }
    bool paused() const { return stopped; }
    void setPaused(bool p);
    QString target() const { return m_target; }
    void setTarget(const QString &host);

    Q_INVOKABLE void probe();

    static Verdict evaluate(const NetMetrics &m);
    static Recommendation recommend(const NetMetrics &m);
    static double gradient(const NetMetrics &current, const NetMetrics &next);
    static bool parsePing(const QString &out, double &avg, double &mdev, double &loss);

    void ingest(const NetMetrics &m);
    QString proofFile() const { return proofPath; }
    QString lastRecordedState() const { return lastState; }

signals:
    void changed();

private:
    void completePing(bool ok);
    void completeTcp(bool ok);
    void finishProbe();
    void appendProof(QVariantMap record);
    void loadChainTip();

    QTimer timer;
    QTimer tcpTimeout;
    QTimer pingTimeout;
    QProcess ping;
    QTcpSocket tcp;
    QElapsedTimer tcpClock;
    QElapsedTimer bwClock;

    QString m_target = "8.8.8.8";
    QString proofPath;
    QString prevHash;
    int tcpPort = 443;
    int streak = 0;
    qint64 counter = 0;

    bool stopped = false;
    bool probeActive = false;
    bool pingDone = false;
    bool tcpDone = false;
    bool tcpOk = false;
    bool pingOk = false;

    double pAvg = 0;
    double pMdev = 0;
    double pLoss = 100;
    quint64 lastBytes = 0;

    bool hasPrev = false;
    NetMetrics prev;
    QString lastState;
    QVariantList health;
    QVariantList latencies;
    QVariantMap snapshot;
};

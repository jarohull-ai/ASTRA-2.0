#pragma once

#include <QElapsedTimer>
#include <QFileSystemWatcher>
#include <QMap>
#include <QObject>
#include <QSettings>
#include <QTimer>
#include <QVariantList>

class Backend : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantList cards READ cards NOTIFY changed)
    Q_PROPERTY(QString accent READ accent NOTIFY changed)
    Q_PROPERTY(QStringList order READ order NOTIFY layoutChanged)
    Q_PROPERTY(bool paused READ paused WRITE setPaused NOTIFY changed)
    Q_PROPERTY(double glass READ glass WRITE setGlass NOTIFY layoutChanged)
    Q_PROPERTY(QString palette READ palette WRITE setPalette NOTIFY layoutChanged)

public:
    explicit Backend(QObject *parent = nullptr, const QString &themeFile = {});

    QVariantList cards() const { return data; }
    QString accent() const { return color; }
    QStringList order() const { return ids; }
    bool paused() const { return stopped; }
    double glass() const { return opacity; }
    QString palette() const { return scheme; }

    void setPaused(bool p);
    void setGlass(double v);
    void setPalette(QString v);

    Q_INVOKABLE void toggle(QString id);
    Q_INVOKABLE void move(QString id, int delta);
    Q_INVOKABLE void reset();
    Q_INVOKABLE QVariantMap card(QString id) const;
    Q_INVOKABLE void sample();
    Q_INVOKABLE void retranslate();

    static double cpuUsage(quint64 total, quint64 idle, quint64 oldTotal, quint64 oldIdle);

signals:
    void changed();
    void layoutChanged();

private:
    struct Snapshot {
        bool valid = false;

        double cpu = -1;
        int cores = 0;

        double memTotalKiB = 0;
        double memUsedKiB = 0;

        bool gpuOk = false;
        double gpuBusy = 0;
        QString gpuCard;
        bool vramOk = false;
        double vramUsedGiB = 0;
        double vramTotalGiB = 0;

        double temp = -1;
        QString tempSensor;

        double diskTotalBytes = 0;
        double diskUsedBytes = 0;
        double diskAvailBytes = 0;
        bool diskIoReady = false;
        double diskIoMiBs = 0;

        bool netReady = false;
        double netDownMiBs = 0;
        double netUpMiBs = 0;
        QStringList netInterfaces;
    };

    void save();
    void reloadTheme();
    void rebuildCards(bool appendHistory);
    void put(const QString &id, const QString &label, const QString &value, const QString &unit,
             const QString &detail, double level, bool available, bool appendHistory);

    QSettings settings;
    QTimer timer;
    QTimer themeDebounce;
    QFileSystemWatcher themeWatcher;
    QElapsedTimer elapsed;

    QString m_themeFile;
    QString omarchyAccent = "#31f7a5";
    QString color = "#31f7a5";
    QString scheme = "omarchy";

    QVariantList data;
    QStringList ids;
    bool stopped = false;
    double opacity = 0.83;

    quint64 lastCpu = 0;
    quint64 lastIdle = 0;
    quint64 lastRx = 0;
    quint64 lastTx = 0;
    quint64 lastDiskSectors = 0;

    Snapshot lastSnapshot;
    QMap<QString, QVariantList> history;
};

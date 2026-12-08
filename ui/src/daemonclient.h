#pragma once

#include <QFileSystemWatcher>
#include <QHash>
#include <QJsonObject>
#include <QLocalSocket>
#include <QMap>
#include <QObject>
#include <QSettings>
#include <QTimer>
#include <QVariantList>
#include <QVariantMap>

class DaemonClient : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool connected READ connected NOTIFY connectionChanged)
    Q_PROPERTY(QString socketPath READ socketPath CONSTANT)
    Q_PROPERTY(QVariantList cards READ cards NOTIFY changed)
    Q_PROPERTY(QString accent READ accent NOTIFY changed)
    Q_PROPERTY(QStringList order READ order NOTIFY layoutChanged)
    Q_PROPERTY(bool paused READ paused WRITE setPaused NOTIFY changed)
    Q_PROPERTY(double glass READ glass WRITE setGlass NOTIFY layoutChanged)
    Q_PROPERTY(QString palette READ palette WRITE setPalette NOTIFY layoutChanged)
    Q_PROPERTY(QVariantMap guard READ guard NOTIFY changed)
    Q_PROPERTY(QVariantMap runtimeGuard READ runtimeGuard NOTIFY changed)
    Q_PROPERTY(QVariantMap paradox READ paradox NOTIFY changed)
    Q_PROPERTY(QVariantMap l1 READ l1 NOTIFY changed)
    Q_PROPERTY(bool l1Busy READ l1Busy NOTIFY l1Changed)
    Q_PROPERTY(QVariantList l1Messages READ l1Messages NOTIFY l1Changed)
    Q_PROPERTY(QVariantList events READ events NOTIFY eventsChanged)
    Q_PROPERTY(QVariantMap chainCheck READ chainCheck NOTIFY chainCheckChanged)
    Q_PROPERTY(QString notice READ notice NOTIFY noticeChanged)
    Q_PROPERTY(bool noticeError READ noticeError NOTIFY noticeChanged)

public:
    explicit DaemonClient(QObject *parent = nullptr, const QString &socketPath = {},
                          const QString &themeFile = {}, bool autoConnect = true);
    ~DaemonClient() override;

    static QString defaultSocketPath();

    bool connected() const { return m_connected; }
    QString socketPath() const { return m_socketPath; }
    QVariantList cards() const { return m_cards; }
    QString accent() const { return m_color; }
    QStringList order() const { return m_order; }
    bool paused() const { return m_paused; }
    double glass() const { return m_glass; }
    QString palette() const { return m_palette; }
    QVariantMap guard() const { return m_guard; }
    QVariantMap runtimeGuard() const { return m_runtimeGuard; }
    QVariantMap paradox() const { return m_paradox; }
    QVariantMap l1() const { return m_l1; }
    bool l1Busy() const { return m_l1Busy; }
    QVariantList l1Messages() const { return m_l1Messages; }
    QVariantList events() const { return m_events; }
    QVariantMap chainCheck() const { return m_chainCheck; }
    QString notice() const { return m_notice; }
    bool noticeError() const { return m_noticeError; }

    void setPaused(bool p);
    void setGlass(double v);
    void setPalette(const QString &v);

    Q_INVOKABLE void toggle(const QString &id);
    Q_INVOKABLE void move(const QString &id, int delta);
    Q_INVOKABLE void reset();
    Q_INVOKABLE QVariantMap card(const QString &id) const;
    Q_INVOKABLE void retranslate();
    Q_INVOKABLE void clearNotice();

    // Daemon RPC commands over astra.sock
    Q_INVOKABLE void setAutoFreeze(bool enabled);
    Q_INVOKABLE void requestAction(const QString &kind, int pid);
    Q_INVOKABLE void confirmAction(const QString &confirmId);
    Q_INVOKABLE void cancelAction(const QString &confirmId);
    Q_INVOKABLE void thawAll();
    Q_INVOKABLE void cleanRuntime();
    Q_INVOKABLE void setParadoxTarget(const QString &host);
    Q_INVOKABLE void verifyChain();
    Q_INVOKABLE void askL1(const QString &prompt);
    Q_INVOKABLE void clearChat();
    Q_INVOKABLE void fetchEvents(int limit = 30);

    // Direct ingestion helper (used by socket reader and unit tests).
    void ingestSnapshot(const QJsonObject &snap, bool appendHistory = true);

signals:
    void changed();
    void layoutChanged();
    void connectionChanged();
    void chainCheckChanged();
    void noticeChanged();
    void l1Changed();
    void eventsChanged();

private:
    void connectToDaemon();
    void sendCommand(const QString &tag, const QJsonObject &cmd);
    void onReadyRead();
    void handleMessage(const QJsonObject &obj);
    void saveLayout();
    void reloadTheme();
    void rebuildCards(bool appendHistory);
    void putCard(const QString &id, const QString &label, const QString &value, const QString &unit,
                 const QString &detail, double level, bool available, bool appendHistory);
    void setNotice(const QString &text, bool isError);

    QSettings m_settings;
    QTimer m_reconnectTimer;
    QTimer m_themeDebounce;
    QTimer m_noticeTimer;
    QFileSystemWatcher m_themeWatcher;
    QLocalSocket m_socket;

    QString m_socketPath;
    QString m_themeFile;
    QString m_omarchyAccent = "#31f7a5";
    QString m_color = "#31f7a5";
    QString m_palette = "omarchy";

    QStringList m_order;
    double m_glass = 0.83;
    bool m_paused = false;
    bool m_connected = false;
    bool m_hasSnapshot = false;

    QByteArray m_rxBuf;
    qint64 m_nextCmdId = 1;
    QHash<qint64, QString> m_pendingTags;

    QJsonObject m_lastSystem;
    QVariantList m_cards;
    QMap<QString, QVariantList> m_history;
    QVariantMap m_guard;
    QVariantMap m_runtimeGuard;
    QVariantMap m_paradox;
    QVariantMap m_l1;
    bool m_l1Busy = false;
    QVariantList m_l1Messages;
    QVariantList m_events;
    QVariantMap m_chainCheck;
    QString m_notice;
    bool m_noticeError = false;
};

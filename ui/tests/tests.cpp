#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalServer>
#include <QLocalSocket>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QSettings>
#include <QTemporaryDir>
#include <QtTest>

#include "daemonclient.h"
#include "translator.h"

static QJsonObject sampleSnapshot() {
    return QJsonObject{
        {"type", "snapshot"},
        {"version", 2},
        {"ts", "2026-12-01T08:00:00Z"},
        {"system",
         QJsonObject{
             {"cpu_pct", 23.4},
             {"cpu_cores", 12},
             {"ram_used_bytes", 15032385536.0},
             {"ram_total_bytes", 33527980032.0},
             {"ram_avail_bytes", 18495594496.0},
             {"gpu_available", true},
             {"gpu_card", "card1"},
             {"gpu_busy_pct", 32.0},
             {"vram_used_bytes", 4831838208.0},
             {"vram_total_bytes", 8589934592.0},
             {"temp_c", 56.5},
             {"temp_sensor", "k10temp"},
             {"disk_total_bytes", 998037782528.0},
             {"disk_used_bytes", 204655669248.0},
             {"disk_avail_bytes", 793382113280.0},
             {"disk_io_mibs", 12.4},
             {"disk_io_ready", true},
             {"net_down_mibs", 1.25},
             {"net_up_mibs", 0.42},
             {"net_ready", true},
             {"net_interfaces", QJsonArray{"wlan0"}},
         }},
        {"guard",
         QJsonObject{
             {"state", "green"},
             {"auto_freeze", false},
             {"frozen", QJsonArray{}},
             {"pending", QJsonArray{}},
             {"top_processes",
              QJsonArray{
                  QJsonObject{{"pid", 1409},
                              {"name", "quickshell"},
                              {"start_time", 100},
                              {"rss_mb", 610.0},
                              {"delta_mb_s", 0.0},
                              {"cpu_pct", 1.2},
                              {"immune", true},
                              {"frozen", false}},
                  QJsonObject{{"pid", 12345},
                              {"name", "chromium"},
                              {"start_time", 200},
                              {"rss_mb", 530.0},
                              {"delta_mb_s", 4.5},
                              {"cpu_pct", 8.0},
                              {"immune", false},
                              {"frozen", false}},
              }},
         }},
        {"paradox",
         QJsonObject{
             {"ready", true},
             {"target", "8.8.8.8"},
             {"score", 100.0},
             {"state", "healthy"},
             {"reason", "healthy"},
             {"breached", QJsonArray{}},
             {"latency_ms", 12.5},
             {"tcp_latency_ms", 9.8},
             {"loss_pct", 0.0},
             {"jitter_ms", 1.2},
             {"bandwidth_pct", 3.0},
             {"link_known", true},
             {"gradient", 0.0},
             {"latency_trend", -0.1},
             {"streak", 0},
             {"level", "L0"},
             {"governor_approved", false},
             {"supervisor_approved", false},
             {"armed", false},
             {"dry_run", true},
             {"proof_path", "/tmp/proof.jsonl"},
             {"proof_entries", 42},
             {"history", QJsonArray{100.0, 100.0}},
             {"latency_history", QJsonArray{12.0, 12.5}},
         }},
    };
}

class Tests : public QObject {
    Q_OBJECT

private:
    QTemporaryDir m_settingsDir;

private slots:
    void initTestCase() {
        QVERIFY(m_settingsDir.isValid());
        QSettings::setPath(QSettings::NativeFormat, QSettings::UserScope, m_settingsDir.path());
    }

    void layoutPersistence() {
        DaemonClient d(nullptr, "/tmp/nonexistent-astra.sock", {}, false);
        d.reset();
        d.toggle("gpu");
        d.move("network", -1);
        d.setGlass(0.65);
        d.setPalette("ice");

        DaemonClient restored(nullptr, "/tmp/nonexistent-astra.sock", {}, false);
        QCOMPARE(restored.order(), d.order());
        QCOMPARE(restored.glass(), 0.65);
        QCOMPARE(restored.accent(), QString("#70ddff"));
        QVERIFY(!restored.order().contains("gpu"));
        d.reset();
    }

    void snapshotIngestionAndRetranslate() {
        QTemporaryDir dir;
        Translator t(dir.path() + "/lang");
        QCoreApplication::installTranslator(&t);
        t.setChoice("en");

        DaemonClient d(nullptr, "/tmp/nonexistent-astra.sock", {}, false);
        QObject::connect(&t, &Translator::changed, &d, &DaemonClient::retranslate);
        d.ingestSnapshot(sampleSnapshot(), true);

        QCOMPARE(d.cards().size(), 6);
        QCOMPARE(d.card("cpu")["label"].toString(), QString("Processor"));
        QVERIFY(d.card("gpu")["detail"].toString().contains("VRAM"));
        QVERIFY(d.card("disk")["detail"].toString().contains("I/O"));
        QCOMPARE(d.guard()["state"].toString(), QString("green"));
        QCOMPARE(d.paradox()["proof_entries"].toInt(), 42);

        d.setPaused(true);
        t.setChoice("pl");
        QCOMPARE(d.card("cpu")["label"].toString(), QString("Procesor"));
        QCOMPARE(d.card("gpu")["label"].toString(), QString("Grafika"));

        QCoreApplication::removeTranslator(&t);
    }

    void localSocketRoundTrip() {
        QTemporaryDir dir;
        const QString sock = dir.path() + "/mock-astra.sock";
        QLocalServer server;
        QVERIFY(server.listen(sock));

        QStringList receivedCmds;
        QObject::connect(&server, &QLocalServer::newConnection, &server, [&] {
            QLocalSocket *peer = server.nextPendingConnection();
            QObject::connect(peer, &QLocalSocket::readyRead, peer, [peer, &receivedCmds] {
                while (peer->canReadLine()) {
                    const QByteArray line = peer->readLine().trimmed();
                    const auto obj = QJsonDocument::fromJson(line).object();
                    const QString cmd = obj.value("cmd").toString();
                    const qint64 id = obj.value("id").toInteger();
                    receivedCmds << cmd;
                    if (cmd == "subscribe") {
                        peer->write(QJsonDocument(QJsonObject{
                                                      {"type", "response"},
                                                      {"id", id},
                                                      {"ok", true},
                                                      {"result", QJsonObject{{"subscribed", true}}}})
                                        .toJson(QJsonDocument::Compact) +
                                    "\n");
                        peer->write(QJsonDocument(sampleSnapshot()).toJson(QJsonDocument::Compact) +
                                    "\n");
                    } else if (cmd == "verify_chain") {
                        peer->write(QJsonDocument(QJsonObject{
                                                      {"type", "response"},
                                                      {"id", id},
                                                      {"ok", true},
                                                      {"result", QJsonObject{{"valid", true},
                                                                             {"entries", 42},
                                                                             {"error", ""}}}})
                                        .toJson(QJsonDocument::Compact) +
                                    "\n");
                    } else if (cmd == "ask_l1") {
                        peer->write(QJsonDocument(QJsonObject{
                                                      {"type", "response"},
                                                      {"id", id},
                                                      {"ok", true},
                                                      {"result",
                                                       QJsonObject{{"answer", "Przyczyna: RAM w normie."},
                                                                   {"model", "gemma-4-e4b"},
                                                                   {"dlp_redactions", 1},
                                                                   {"dlp_rules", QJsonArray{"GitHub Token"}}}}})
                                        .toJson(QJsonDocument::Compact) +
                                    "\n");
                    } else if (cmd == "recent_events") {
                        peer->write(QJsonDocument(QJsonObject{
                                                      {"type", "response"},
                                                      {"id", id},
                                                      {"ok", true},
                                                      {"result",
                                                       QJsonArray{QJsonObject{
                                                           {"id", 1},
                                                           {"timestamp", 1796100000000.0},
                                                           {"event_type", "DLP_REDACTION_APPLIED"},
                                                           {"details", "redacted 1 item"}}}}})
                                        .toJson(QJsonDocument::Compact) +
                                    "\n");
                    }
                    peer->flush();
                }
            });
        });

        DaemonClient client(nullptr, sock, {}, true);
        QTRY_VERIFY_WITH_TIMEOUT(client.connected(), 1500);
        QTRY_COMPARE_WITH_TIMEOUT(client.paradox()["proof_entries"].toInt(), 42, 1500);

        client.verifyChain();
        QTRY_COMPARE_WITH_TIMEOUT(client.chainCheck()["checked"].toBool(), true, 1500);
        QCOMPARE(client.chainCheck()["valid"].toBool(), true);

        client.askL1("Check my RAM");
        QTRY_COMPARE_WITH_TIMEOUT(client.l1Busy(), false, 1500);
        QCOMPARE(client.l1Messages().size(), 2);
        QCOMPARE(client.l1Messages().last().toMap()["dlp_redactions"].toInt(), 1);

        client.fetchEvents(10);
        QTRY_COMPARE_WITH_TIMEOUT(client.events().size(), 1, 1500);
        QCOMPARE(client.events().first().toMap()["event_type"].toString(),
                 QString("DLP_REDACTION_APPLIED"));

        QVERIFY(receivedCmds.contains("subscribe"));
        QVERIFY(receivedCmds.contains("verify_chain"));
        QVERIFY(receivedCmds.contains("ask_l1"));
        QVERIFY(receivedCmds.contains("recent_events"));
    }

    void realWindow() {
        QQuickStyle::setStyle("Material");
        QTemporaryDir td;
        Translator tr(td.path() + "/none");
        DaemonClient daemon(nullptr, "/tmp/nonexistent-astra.sock", {}, false);
        daemon.reset();
        daemon.ingestSnapshot(sampleSnapshot(), true);

        QQmlApplicationEngine e;
        e.rootContext()->setContextProperty("daemon", &daemon);
        e.rootContext()->setContextProperty("i18n", &tr);
        e.load(QUrl("qrc:/Main.qml"));
        QVERIFY(!e.rootObjects().isEmpty());

        auto *w = qobject_cast<QQuickWindow *>(e.rootObjects().first());
        QVERIFY(w);
        QTest::qWait(200);
        QTest::keyClick(w, Qt::Key_E);
        QCOMPARE(w->property("editing").toBool(), true);
        QTest::keyClick(w, Qt::Key_Escape);
        QCOMPARE(w->property("editing").toBool(), false);
        QTest::keyClick(w, Qt::Key_Space);
        QVERIFY(daemon.paused());
        w->resize(820, 680);
        QTest::qWait(150);
        QVERIFY(!w->grabWindow().isNull());
    }
};

QTEST_MAIN(Tests)
#include "tests.moc"

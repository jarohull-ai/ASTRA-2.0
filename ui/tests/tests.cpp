#include <QCryptographicHash>
#include <QFile>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QSettings>
#include <QTemporaryDir>
#include <QtTest>

#include "backend.h"
#include "paradox.h"
#include "translator.h"

class Tests : public QObject {
    Q_OBJECT

private:
    QTemporaryDir m_settingsDir;

private slots:
    void initTestCase() {
        QVERIFY(m_settingsDir.isValid());
        // Isolate every test from the user's real ~/.config/astramon/astramon.conf.
        QSettings::setPath(QSettings::NativeFormat, QSettings::UserScope, m_settingsDir.path());
    }

    void cpuDeltas() {
        QCOMPARE(Backend::cpuUsage(200, 100, 100, 50), 50.0);
        QCOMPARE(Backend::cpuUsage(100, 100, 0, 0), -1.0);
        QCOMPARE(Backend::cpuUsage(90, 80, 100, 90), -1.0);
    }

    void persistence() {
        Backend b;
        b.reset();
        b.toggle("gpu");
        b.move("network", -1);
        b.setGlass(0.6);
        b.setPalette("ice");

        Backend restored;
        QCOMPARE(restored.order(), b.order());
        QCOMPARE(restored.glass(), 0.6);
        QCOMPARE(restored.accent(), QString("#70ddff"));
        QVERIFY(!restored.order().contains("gpu"));
        b.reset();
    }

    void readings() {
        Backend b;
        QTest::qWait(1100);
        b.sample();
        QCOMPARE(b.cards().size(), 6);
        QVERIFY(b.card("cpu")["available"].toBool());
        QVERIFY(b.card("memory")["available"].toBool());
        QVERIFY(b.card("cpu")["level"].toDouble() >= 0);
        QVERIFY(b.card("cpu")["level"].toDouble() <= 100);
    }

    void themeWatcherLive() {
        QTemporaryDir dir;
        const QString colorsPath = dir.path() + "/colors.toml";
        {
            QFile f(colorsPath);
            QVERIFY(f.open(QIODevice::WriteOnly));
            f.write("accent = \"#112233\"\n");
        }
        Backend b(nullptr, colorsPath);
        b.setPalette("omarchy");
        QCOMPARE(b.accent(), QString("#112233"));

        {
            QFile f(colorsPath);
            QVERIFY(f.open(QIODevice::WriteOnly | QIODevice::Truncate));
            f.write("accent = \"#aabbcc\"\n");
        }
        QTRY_COMPARE_WITH_TIMEOUT(b.accent(), QString("#aabbcc"), 1000);
    }

    void retranslateWhilePaused() {
        QTemporaryDir dir;
        Translator t(dir.path() + "/lang");
        QCoreApplication::installTranslator(&t);
        t.setChoice("en");

        Backend b;
        QObject::connect(&t, &Translator::changed, &b, &Backend::retranslate);
        b.setPaused(true);
        QCOMPARE(b.card("cpu")["label"].toString(), QString("Processor"));

        t.setChoice("pl");
        QCOMPARE(b.card("cpu")["label"].toString(), QString("Procesor"));

        QCoreApplication::removeTranslator(&t);
    }

    void paradoxGovernorParity() {
        // Same cases as jfp-paradox rust-core test_governor_normal_and_critical.
        NetMetrics n;
        n.latency = 20;
        n.loss = 0;
        n.jitter = 2;
        n.bandwidth = 30;
        const auto v1 = Paradox::evaluate(n);
        QVERIFY(!v1.critical);
        QCOMPARE(v1.score, 100.0);
        QCOMPARE(v1.reason, QString("healthy"));

        NetMetrics d;
        d.latency = 550;
        d.loss = 2;
        d.jitter = 40;
        d.bandwidth = 85;
        const auto v2 = Paradox::evaluate(d);
        QVERIFY(v2.critical);
        QVERIFY(v2.score < 50);
        QCOMPARE(v2.reason, QString("critical_state"));

        NetMetrics c;
        c.latency = 600;
        c.loss = 6;
        c.jitter = 120;
        c.bandwidth = 10;
        const auto v3 = Paradox::evaluate(c);
        QCOMPARE(v3.score, 0.0);
        QCOMPARE(v3.breached,
                 QStringList({"latency_critical", "packet_loss_critical", "jitter_critical"}));

        NetMetrics s;
        s.tcp = false;
        const auto v4 = Paradox::evaluate(s);
        QCOMPARE(v4.reason, QString("sensor_missing"));
        QCOMPARE(v4.score, 0.0);

        NetMetrics h;
        h.latency = 250;
        const auto v5 = Paradox::evaluate(h);
        QVERIFY(!v5.critical);
        QCOMPARE(v5.score, 80.0);

        QCOMPARE(Paradox::recommend(c).name, QString("set_qdisc"));
        QCOMPARE(Paradox::recommend(h).name, QString("set_tcp_window"));
        QVERIFY(!Paradox::recommend(n).valid);
        QCOMPARE(Paradox::gradient(n, d), 280.4);
    }

    void paradoxPingParse() {
        double a, m, l;
        QVERIFY(Paradox::parsePing(
            "5 packets transmitted, 5 received, 0% packet loss, time 802ms\n"
            "rtt min/avg/max/mdev = 15.470/16.173/18.040/1.080 ms",
            a, m, l));
        QCOMPARE(a, 16.173);
        QCOMPARE(m, 1.08);
        QCOMPARE(l, 0.0);

        QVERIFY(!Paradox::parsePing("5 packets transmitted, 0 received, 100% packet loss", a, m, l));
        QCOMPARE(l, 100.0);
        QVERIFY(!Paradox::parsePing("", a, m, l));
    }

    void paradoxProofChainAndTailReload() {
        QTemporaryDir dir;
        const QString f = dir.path() + "/proof.jsonl";
        int expectedEntries = 0;

        {
            Paradox p(nullptr, f, false);
            NetMetrics ok;
            ok.latency = 20;
            NetMetrics bad;
            bad.latency = 600;
            bad.loss = 6;
            // Generate > 50 entries (> 12 KiB) to exercise tail-seek reload beyond the 8 KiB window.
            p.ingest(ok);
            for (int i = 0; i < 30; i++) {
                p.ingest(bad);
                p.ingest(ok);
            }
            expectedEntries = p.state()["entries"].toInt();
            QCOMPARE(expectedEntries, 61);
            QCOMPARE(p.state()["state"].toString(), QString("healthy"));
        }

        // Restarting in the same healthy state must NOT append a duplicate state_change.
        {
            Paradox p(nullptr, f, false);
            QCOMPARE(p.lastRecordedState(), QString("healthy"));
            NetMetrics ok;
            ok.latency = 15;
            p.ingest(ok);
            QCOMPARE(p.state()["entries"].toInt(), expectedEntries);

            NetMetrics bad;
            bad.latency = 600;
            p.ingest(bad);
            expectedEntries++;
            QCOMPARE(p.state()["entries"].toInt(), expectedEntries);
        }

        QFile in(f);
        QVERIFY(in.open(QIODevice::ReadOnly));
        QString prev(64, '0');
        int count = 0;
        for (const auto &line : in.readAll().split('\n')) {
            if (line.trimmed().isEmpty())
                continue;
            auto o = QJsonDocument::fromJson(line).object();
            QCOMPARE(o["prev_hash"].toString(), prev);
            const QString rec = o["entry_hash"].toString();
            o.remove("entry_hash");
            QCryptographicHash h(QCryptographicHash::Sha256);
            h.addData(prev.toUtf8());
            h.addData(QJsonDocument(o).toJson(QJsonDocument::Compact));
            QCOMPARE(QString::fromLatin1(h.result().toHex()), rec);
            QCOMPARE(o["counter"].toInt(), count);
            prev = rec;
            count++;
        }
        QCOMPARE(count, expectedEntries);
    }

    void paradoxTargetValidation() {
        QTemporaryDir dir;
        Paradox p(nullptr, dir.path() + "/p.jsonl", false);
        p.setTarget("1.1.1.1");
        QCOMPARE(p.target(), QString("1.1.1.1"));
        p.setTarget("-c 5 8.8.8.8");
        QCOMPARE(p.target(), QString("1.1.1.1"));
        p.setTarget("router.local");
        QCOMPARE(p.target(), QString("router.local"));
    }

    void languageSwitch() {
        QTemporaryDir d;
        Translator t(d.path() + "/lang");
        QCoreApplication::installTranslator(&t);
        t.setChoice("pl");
        QCOMPARE(t.language(), QString("pl"));
        QCOMPARE(QCoreApplication::translate("x", "Edit layout"), QString("Edytuj układ"));
        QCOMPARE(QCoreApplication::translate("x", "Processor"), QString("Procesor"));
        QCOMPARE(QCoreApplication::translate("x", "●  ONLINE"), QString("●  AKTYWNY"));

        t.setChoice("en");
        QCOMPARE(t.language(), QString("en"));
        QCOMPARE(QCoreApplication::translate("x", "Edit layout"), QString("Edit layout"));

        t.setChoice("auto");
        QCOMPARE(t.choice(), QString("auto"));
        QCOMPARE(t.language(), QString("en"));
        t.setChoice("bogus!");
        QCOMPARE(t.choice(), QString("auto"));
        QCoreApplication::removeTranslator(&t);
    }

    void realWindow() {
        QQuickStyle::setStyle("Material");
        Backend b;
        b.reset();
        QTemporaryDir pd;
        Paradox px(nullptr, pd.path() + "/p.jsonl", false);
        Translator tr(pd.path() + "/none");
        QQmlApplicationEngine e;
        e.rootContext()->setContextProperty("backend", &b);
        e.rootContext()->setContextProperty("paradox", &px);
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
        QVERIFY(b.paused());
        w->resize(720, 600);
        QTest::qWait(150);
        QVERIFY(!w->grabWindow().isNull());
    }
};

QTEST_MAIN(Tests)
#include "tests.moc"

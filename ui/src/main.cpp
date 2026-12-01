#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QSettings>
#include <QTimer>

#include "daemonclient.h"
#include "translator.h"

int main(int argc, char **argv) {
    bool capture = false;
    QString socketPath;
    for (int i = 1; i < argc; i++) {
        const QString arg(argv[i]);
        if (arg == "--screenshot")
            capture = true;
        else if (arg == "--socket" && i + 1 < argc)
            socketPath = QString::fromLocal8Bit(argv[++i]);
    }
    if (capture)
        qputenv("QT_QPA_PLATFORM", "offscreen");

    QGuiApplication app(argc, argv);
    app.setApplicationName("astra2");
    app.setOrganizationName("astra2");
    app.setDesktopFileName("astra2");
    QQuickStyle::setStyle("Material");

    Translator translator;
    {
        QSettings st("astra2", "astra2");
        translator.setChoice(st.value("language", "auto").toString());
    }
    QObject::connect(&translator, &Translator::changed, &translator, [&] {
        QSettings st("astra2", "astra2");
        st.setValue("language", translator.choice());
    });
    app.installTranslator(&translator);

    // Declare DaemonClient before engine so QML tears down while context objects are alive.
    DaemonClient daemon(nullptr, socketPath);
    QObject::connect(&translator, &Translator::changed, &daemon, &DaemonClient::retranslate);

    QQmlApplicationEngine engine;
    QObject::connect(&translator, &Translator::changed, &engine, &QQmlEngine::retranslate);
    engine.rootContext()->setContextProperty("daemon", &daemon);
    engine.rootContext()->setContextProperty("i18n", &translator);

    engine.load(QUrl("qrc:/Main.qml"));
    if (engine.rootObjects().isEmpty())
        return 1;

    if (capture) {
        QTimer::singleShot(3000, &app, [&] {
            auto *w = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
            const int idx = app.arguments().indexOf("--screenshot");
            const QString out = app.arguments().value(idx + 1, "/tmp/astra2.png");
            const bool ok = w && w->grabWindow().save(out);
            app.exit(ok ? 0 : 2);
        });
    }

    return app.exec();
}

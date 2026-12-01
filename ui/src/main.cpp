#include <QGuiApplication>
#include <QJsonDocument>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QSettings>
#include <QTimer>
#include <cstdio>

#include "backend.h"
#include "paradox.h"
#include "translator.h"

int main(int argc, char **argv) {
    bool capture = false;
    bool probe = false;
    for (int i = 1; i < argc; i++) {
        capture |= QString(argv[i]) == "--screenshot";
        probe |= QString(argv[i]) == "--probe";
    }
    if (capture || probe)
        qputenv("QT_QPA_PLATFORM", "offscreen");

    QGuiApplication app(argc, argv);
    app.setApplicationName("astramon");
    app.setOrganizationName("astramon");
    app.setDesktopFileName("astramon");
    QQuickStyle::setStyle("Material");

    Translator translator;
    {
        QSettings st("astramon", "astramon");
        translator.setChoice(st.value("language", "auto").toString());
    }
    QObject::connect(&translator, &Translator::changed, &translator, [&] {
        QSettings st("astramon", "astramon");
        st.setValue("language", translator.choice());
    });
    app.installTranslator(&translator);

    Backend backend;
    QObject::connect(&translator, &Translator::changed, &backend, &Backend::retranslate);

    if (probe) {
        QTimer::singleShot(1100, &app, [&] {
            backend.sample();
            puts(QJsonDocument::fromVariant(backend.cards()).toJson().constData());
            app.quit();
        });
        return app.exec();
    }

    // Declare Paradox before engine so QML tears down before any context object is destroyed.
    Paradox paradox;
    QObject::connect(&backend, &Backend::changed, &paradox, [&] {
        if (paradox.paused() != backend.paused())
            paradox.setPaused(backend.paused());
    });

    QQmlApplicationEngine engine;
    QObject::connect(&translator, &Translator::changed, &engine, &QQmlEngine::retranslate);

    engine.rootContext()->setContextProperty("backend", &backend);
    engine.rootContext()->setContextProperty("paradox", &paradox);
    engine.rootContext()->setContextProperty("i18n", &translator);

    engine.load(QUrl("qrc:/Main.qml"));
    if (engine.rootObjects().isEmpty())
        return 1;

    if (capture) {
        QTimer::singleShot(3500, &app, [&] {
            auto *w = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
            const int idx = app.arguments().indexOf("--screenshot");
            const QString out = app.arguments().value(idx + 1, "/tmp/astramon.png");
            const bool ok = w && w->grabWindow().save(out);
            app.exit(ok ? 0 : 2);
        });
    }

    return app.exec();
}

QT += core gui qml quick quickcontrols2 network testlib
CONFIG += c++17 release
TARGET = astra2-tests
INCLUDEPATH += ../src
SOURCES += tests.cpp ../src/daemonclient.cpp ../src/translator.cpp
HEADERS += ../src/daemonclient.h ../src/translator.h
RESOURCES += ../src/resources.qrc

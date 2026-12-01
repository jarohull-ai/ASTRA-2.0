QT += core gui qml quick quickcontrols2 network
CONFIG += c++17 release
TARGET = astramon
SOURCES += src/main.cpp src/daemonclient.cpp src/translator.cpp
HEADERS += src/daemonclient.h src/translator.h
RESOURCES += src/resources.qrc

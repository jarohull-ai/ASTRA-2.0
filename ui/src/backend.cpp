#include "backend.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QLocale>
#include <QRegularExpression>
#include <QStorageInfo>
#include <algorithm>
#include <cmath>

static const QStringList kValidTiles{"cpu", "memory", "gpu", "thermal", "disk", "network"};

static QByteArray readFile(const QString &path) {
    QFile f(path);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
}

static QString formatNumber(double n, int precision = 1) {
    return QLocale().toString(n, 'f', precision);
}

Backend::Backend(QObject *parent, const QString &themeFile)
    : QObject(parent),
      settings("astramon", "astramon"),
      m_themeFile(themeFile.isEmpty()
                      ? QDir::homePath() + "/.local/state/omarchy/current/theme/colors.toml"
                      : themeFile) {
    ids = settings.value("tiles", kValidTiles).toStringList();
    for (auto it = ids.begin(); it != ids.end();) {
        if (!kValidTiles.contains(*it))
            it = ids.erase(it);
        else
            ++it;
    }
    ids.removeDuplicates();

    opacity = std::clamp(settings.value("glass", 0.83).toDouble(), 0.45, 0.98);
    scheme = settings.value("palette", "omarchy").toString();

    themeDebounce.setSingleShot(true);
    themeDebounce.setInterval(80);
    connect(&themeWatcher, &QFileSystemWatcher::fileChanged, this, [this] { themeDebounce.start(); });
    connect(&themeWatcher, &QFileSystemWatcher::directoryChanged, this, [this] { themeDebounce.start(); });
    connect(&themeDebounce, &QTimer::timeout, this, &Backend::reloadTheme);

    reloadTheme();
    elapsed.start();
    sample();

    connect(&timer, &QTimer::timeout, this, &Backend::sample);
    timer.start(1000);
}

double Backend::cpuUsage(quint64 total, quint64 idle, quint64 oldTotal, quint64 oldIdle) {
    if (!oldTotal || total <= oldTotal || idle < oldIdle)
        return -1;
    return std::clamp(100.0 * (1.0 - double(idle - oldIdle) / double(total - oldTotal)), 0.0, 100.0);
}

void Backend::setPaused(bool p) {
    if (stopped == p)
        return;
    if (stopped && !p) {
        lastCpu = 0;
        lastIdle = 0;
        lastRx = 0;
        lastTx = 0;
        lastDiskSectors = 0;
        elapsed.restart();
    }
    stopped = p;
    emit changed();
}

void Backend::save() {
    settings.setValue("tiles", ids);
    settings.setValue("glass", opacity);
    settings.setValue("palette", scheme);
    settings.sync();
    emit layoutChanged();
}

void Backend::setGlass(double v) {
    opacity = std::clamp(v, 0.45, 0.98);
    save();
}

void Backend::setPalette(QString v) {
    scheme = v;
    save();
    reloadTheme();
}

void Backend::toggle(QString id) {
    if (ids.contains(id))
        ids.removeAll(id);
    else if (kValidTiles.contains(id))
        ids.append(id);
    save();
}

void Backend::move(QString id, int delta) {
    const int i = ids.indexOf(id);
    const int j = i + delta;
    if (i >= 0 && j >= 0 && j < ids.size()) {
        ids.move(i, j);
        save();
    }
}

void Backend::reset() {
    ids = kValidTiles;
    opacity = 0.83;
    scheme = "omarchy";
    save();
    reloadTheme();
    sample();
}

QVariantMap Backend::card(QString id) const {
    for (const auto &v : data) {
        const auto map = v.toMap();
        if (map.value("id") == id)
            return map;
    }
    return {};
}

// Watch Omarchy's theme directory and symlink parent instead of polling disk every second.
void Backend::reloadTheme() {
    const auto paths = themeWatcher.files() + themeWatcher.directories();
    if (!paths.isEmpty())
        themeWatcher.removePaths(paths);

    const QFileInfo fi(m_themeFile);
    const QString themeDir = fi.absolutePath();
    const QString parentDir = QFileInfo(themeDir).absolutePath();
    if (QFileInfo::exists(parentDir))
        themeWatcher.addPath(parentDir);
    if (QFileInfo::exists(themeDir))
        themeWatcher.addPath(themeDir);
    if (fi.exists())
        themeWatcher.addPath(m_themeFile);

    const QString theme = QString::fromUtf8(readFile(m_themeFile));
    static const QRegularExpression accentRe("accent\\s*=\\s*\"(#[0-9a-fA-F]{6})\"");
    const auto match = accentRe.match(theme);
    omarchyAccent = match.hasMatch() ? match.captured(1) : QStringLiteral("#31f7a5");

    const QString nextColor =
        scheme == "ice" ? QStringLiteral("#70ddff")
                        : (scheme == "amber" ? QStringLiteral("#ffbb66") : omarchyAccent);
    if (nextColor != color) {
        color = nextColor;
        emit changed();
    }
}

void Backend::retranslate() {
    if (!lastSnapshot.valid)
        return;
    rebuildCards(false);
    emit changed();
}

void Backend::put(const QString &id, const QString &label, const QString &value, const QString &unit,
                  const QString &detail, double level, bool available, bool appendHistory) {
    auto &h = history[id];
    if (appendHistory && available) {
        h.append(level);
        while (h.size() > 90)
            h.removeFirst();
    }
    data.append(QVariantMap{
        {"id", id},
        {"label", label},
        {"value", available ? value : QString::fromUtf8("—")},
        {"unit", available ? unit : QString()},
        {"detail", detail},
        {"level", level},
        {"available", available},
        {"history", h},
    });
}

void Backend::rebuildCards(bool appendHistory) {
    const auto &s = lastSnapshot;
    data.clear();

    put("cpu", tr("Processor"), formatNumber(s.cpu), "%",
        tr("%1 logical cores · 1 s sampling").arg(s.cores), s.cpu, s.cpu >= 0, appendHistory);

    const double memAvailGiB = (s.memTotalKiB - s.memUsedKiB) / 1048576.0;
    const double memTotalGiB = s.memTotalKiB / 1048576.0;
    const double memUsedGiB = s.memUsedKiB / 1048576.0;
    const double memPct = s.memTotalKiB > 0 ? 100.0 * s.memUsedKiB / s.memTotalKiB : 0.0;
    put("memory", tr("Memory"), formatNumber(memUsedGiB), "GiB",
        tr("%1 GiB available / %2 GiB total").arg(formatNumber(memAvailGiB), formatNumber(memTotalGiB)),
        memPct, s.memTotalKiB > 0, appendHistory);

    if (s.gpuOk) {
        const QString gpuDetail =
            s.vramOk
                ? tr("%1 / %2 GiB VRAM · %3")
                      .arg(formatNumber(s.vramUsedGiB), formatNumber(s.vramTotalGiB), s.gpuCard)
                : s.gpuCard + " · " + tr("GPU engine utilization");
        put("gpu", tr("Graphics"), formatNumber(s.gpuBusy, 0), "%", gpuDetail, s.gpuBusy, true,
            appendHistory);
    } else {
        put("gpu", tr("Graphics"), {}, {}, tr("GPU utilization unavailable from this driver"), 0, false,
            appendHistory);
    }

    put("thermal", tr("Thermals"), formatNumber(s.temp), QString::fromUtf8("°C"),
        s.temp >= 0 ? tr("CPU · highest sensor reading (%1)").arg(s.tempSensor)
                    : tr("CPU temperature sensor unavailable"),
        s.temp, s.temp >= 0, appendHistory);

    const double diskUsedGiB = s.diskUsedBytes / 1073741824.0;
    const double diskAvailGiB = s.diskAvailBytes / 1073741824.0;
    const QString diskDetail =
        s.diskIoReady
            ? tr("Root volume · %1 GiB free · I/O %2 MiB/s")
                  .arg(formatNumber(diskAvailGiB, 0), formatNumber(s.diskIoMiBs, 1))
            : tr("Root volume · %1 GiB free").arg(formatNumber(diskAvailGiB, 0));
    put("disk", tr("Storage"), formatNumber(diskUsedGiB, 0), "GiB", diskDetail,
        s.diskIoReady ? s.diskIoMiBs : 0.0, s.diskTotalBytes > 0, appendHistory);

    put("network", tr("Network"), formatNumber(s.netDownMiBs, 2), "MiB/s",
        s.netInterfaces.isEmpty()
            ? tr("No active network interface")
            : tr("↑ %1 MiB/s · %2").arg(formatNumber(s.netUpMiBs, 2), s.netInterfaces.join(", ")),
        s.netDownMiBs, s.netReady, appendHistory);
}

void Backend::sample() {
    if (stopped) {
        elapsed.restart();
        emit changed();
        return;
    }

    const double seconds = std::max(0.001, elapsed.restart() / 1000.0);
    Snapshot s;
    s.valid = true;

    // CPU
    const auto statLines = readFile("/proc/stat").split('\n');
    const auto fields = statLines.value(0).simplified().split(' ');
    quint64 total = 0;
    for (int i = 1; i < std::min(9, int(fields.size())); i++)
        total += fields[i].toULongLong();
    const quint64 idle = fields.value(4).toULongLong() + fields.value(5).toULongLong();
    s.cpu = cpuUsage(total, idle, lastCpu, lastIdle);
    lastCpu = total;
    lastIdle = idle;

    for (const auto &line : statLines) {
        if (line.startsWith("cpu") && line.size() > 3 && line[3] >= '0' && line[3] <= '9')
            s.cores++;
    }

    // Memory
    QMap<QByteArray, quint64> mem;
    for (const auto &line : readFile("/proc/meminfo").split('\n')) {
        const auto parts = line.simplified().split(' ');
        if (parts.size() > 1)
            mem[parts[0]] = parts[1].toULongLong();
    }
    s.memTotalKiB = double(mem["MemTotal:"]);
    s.memUsedKiB = std::max(0.0, s.memTotalKiB - double(mem["MemAvailable:"]));

    // GPU busy % + VRAM (amdgpu / sysfs-compatible drivers)
    for (const auto &cardName : QDir("/sys/class/drm").entryList({"card*"}, QDir::Dirs | QDir::NoDotAndDotDot)) {
        if (cardName.contains('-'))
            continue;
        const QString devDir = "/sys/class/drm/" + cardName + "/device";
        bool ok = false;
        const double busy = readFile(devDir + "/gpu_busy_percent").trimmed().toDouble(&ok);
        if (!ok)
            continue;
        s.gpuOk = true;
        s.gpuBusy = busy;
        s.gpuCard = cardName;

        bool okUsed = false, okTotal = false;
        const quint64 vramUsed = readFile(devDir + "/mem_info_vram_used").trimmed().toULongLong(&okUsed);
        const quint64 vramTotal = readFile(devDir + "/mem_info_vram_total").trimmed().toULongLong(&okTotal);
        if (okUsed && okTotal && vramTotal > 0) {
            s.vramOk = true;
            s.vramUsedGiB = double(vramUsed) / 1073741824.0;
            s.vramTotalGiB = double(vramTotal) / 1073741824.0;
        }
        break;
    }

    // CPU Thermals
    for (const auto &d : QDir("/sys/class/hwmon").entryList(QDir::Dirs | QDir::NoDotAndDotDot)) {
        const QString base = "/sys/class/hwmon/" + d;
        const QString name = QString::fromUtf8(readFile(base + "/name")).trimmed();
        if (name != "coretemp" && name != "k10temp" && name != "zenpower")
            continue;
        for (const auto &f : QDir(base).entryList({"temp*_input"}, QDir::Files)) {
            bool ok = false;
            const double t = readFile(base + "/" + f).trimmed().toDouble(&ok) / 1000.0;
            if (ok && t > s.temp && t < 160.0) {
                s.temp = t;
                s.tempSensor = name;
            }
        }
    }

    // Storage capacity + physical block device I/O throughput
    const QStorageInfo disk = QStorageInfo::root();
    s.diskTotalBytes = double(disk.bytesTotal());
    s.diskUsedBytes = s.diskTotalBytes - double(disk.bytesFree());
    s.diskAvailBytes = double(disk.bytesAvailable());

    quint64 diskSectors = 0;
    for (const auto &line : readFile("/proc/diskstats").split('\n')) {
        const auto parts = line.simplified().split(' ');
        if (parts.size() < 10)
            continue;
        const QString dev = QString::fromUtf8(parts[2]);
        // Only count physical whole disks (/sys/block/<dev>/device exists), avoiding
        // double counting partitions, dm-crypt mappings, loop and zram devices.
        if (!QFileInfo::exists("/sys/block/" + dev + "/device"))
            continue;
        diskSectors += parts[5].toULongLong() + parts[9].toULongLong();
    }
    if (lastDiskSectors > 0 && diskSectors >= lastDiskSectors) {
        s.diskIoReady = true;
        // Linux /proc/diskstats reports 512-byte sectors.
        s.diskIoMiBs = double(diskSectors - lastDiskSectors) * 512.0 / seconds / 1048576.0;
    }
    lastDiskSectors = diskSectors;

    // Network
    quint64 rx = 0, tx = 0;
    for (const auto &line : readFile("/proc/net/dev").split('\n')) {
        const int pos = line.indexOf(':');
        if (pos < 0)
            continue;
        const QString name = QString::fromUtf8(line.left(pos)).trimmed();
        if (name == "lo")
            continue;
        if (readFile("/sys/class/net/" + name + "/operstate").trimmed() != "up")
            continue;
        const auto parts = line.mid(pos + 1).simplified().split(' ');
        if (parts.size() < 9)
            continue;
        rx += parts[0].toULongLong();
        tx += parts[8].toULongLong();
        s.netInterfaces << name;
    }
    s.netReady = lastRx > 0 && rx >= lastRx && tx >= lastTx;
    s.netDownMiBs = s.netReady ? double(rx - lastRx) / seconds / 1048576.0 : 0.0;
    s.netUpMiBs = s.netReady ? double(tx - lastTx) / seconds / 1048576.0 : 0.0;
    lastRx = rx;
    lastTx = tx;

    lastSnapshot = s;
    rebuildCards(true);
    emit changed();
}

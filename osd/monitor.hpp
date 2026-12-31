#pragma once

#include "profile.hpp"
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QString>
#include <ctime>

namespace Xmg {
inline QByteArray readLine(const QString &path)
{
    QFile f(path);
    if (!f.open(QIODevice::ReadOnly)) return {};
    return f.read(128).trimmed();
}

inline qint64 bootMs()
{
    timespec t{};
    clock_gettime(CLOCK_BOOTTIME, &t);
    return qint64(t.tv_sec) * 1000 + t.tv_nsec / 1000000;
}

// Resolve a bound device only. Never open an input device or a write attribute.
class Sensors {
    const QString sys;
    const QString bus;
    const QString rapl;
public:
    explicit Sensors(const QString &root = QStringLiteral("/sys"))
        : sys(root), bus(root + "/bus/wmi/drivers/xmg-e20/"),
          rapl(root + "/class/powercap/intel-rapl:0/") {}

    QByteArray powerSource() const
    {
        return readLine(sys + "/class/power_supply/AC0/online");
    }

    bool isE20() const
    {
        const auto d = sys + "/class/dmi/id/";
        return readLine(d + "product_name") == "XMG NEO (CML/E20)" &&
               readLine(d + "board_name") == "GMxMPxW" &&
               readLine(d + "bios_version") == "N.1.06" &&
               readLine(d + "ec_firmware_release") == "1.18";
    }

    Maybe status(bool automatic = false) const
    {
        if (QFileInfo(bus + "module").canonicalFilePath() != sys + "/module/xmg_e20") {
            return {};
        }
        const auto names = QDir(bus).entryList(
            {"ABBC0F6F-8EA1-11D1-00A0-C90629100000-*"}, QDir::Dirs | QDir::NoDotAndDotDot);
        if (names.size() != 1) return {};
        const auto line = readLine(bus + names.first() + "/xmg_status");
        if (automatic && !line.endsWith(" auto rw")) return {};
        return parseStatus(line);
    }

    Maybe powerHint() const
    {
        return hint(readLine(rapl + "constraint_0_power_limit_uw"),
                    readLine(rapl + "constraint_1_power_limit_uw"));
    }

    Maybe verifiedLimits() const
    {
        if (readLine(rapl + "name") != "package-0" ||
            readLine(rapl + "enabled") != "1" ||
            readLine(rapl + "constraint_0_name") != "long_term" ||
            readLine(rapl + "constraint_1_name") != "short_term") return {};
        const auto first = powerHint();
        return first && first == powerHint() ? first : Maybe{};
    }
};

// Both the hardware key and a UI selection must settle first. The Linux
// profile is an optional consequence, never a source of hardware commands.
inline QString syncTarget(Maybe changed, Maybe observed, Maybe limits,
                          const QByteArray &ac, const QByteArray &preference)
{
    // On battery multiple modes share 50/50 W. Only the repeated, direct
    // controller reads can identify a mode there. Never infer one from PLs.
    if (!changed || changed != observed || preference != "1\n" ||
        (ac != "0" && ac != "1") || (ac == "1" && changed != limits)) return {};
    return *changed == Mode::Overboost ? QStringLiteral("performance")
                                       : QStringLiteral("balanced");
}

class Watch {
    Changes state;
    Maybe previousHint;
    qint64 lastTick = -1;
    qint64 nextCheck = 0;
    int quickChecks = 0;
    int failures = 0;

public:
    Maybe pendingMode() const { return state.pendingMode(); }

    // Only the two inexpensive powercap values are polled frequently. A change
    // wakes the controller reader. Low-frequency checks cover unrecognised
    // limits and cases where the firmware has not yet updated both values.
    template <class Reader>
    Maybe poll(qint64 now, Maybe power, Reader readController)
    {
        if (lastTick < 0 || now - lastTick > 3500 || now < lastTick) {
            state.reset();
            previousHint = power;
            nextCheck = now;
            quickChecks = failures = 0;
        }
        lastTick = now;
        if (power != previousHint) {
            previousHint = power;
            quickChecks = 4;
        }
        if (!state.pending() && quickChecks == 0 && now < nextCheck) return {};
        if (quickChecks > 0) --quickChecks;

        const auto mode = readController();
        if (!mode) {
            state.observe({});
            if (++failures >= 3) state.reset();
            nextCheck = now + (failures >= 3 ? 5000 : 650);
            return {};
        }
        failures = 0;
        const auto changed = state.observe(mode);
        if (mode == power && !state.pending()) quickChecks = 0;
        nextCheck = now + (power == mode ? 15000 : 1500);
        return changed;
    }
};
} // namespace Xmg

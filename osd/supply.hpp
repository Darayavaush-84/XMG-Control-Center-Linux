#pragma once

#include <QByteArray>
#include <QFile>
#include <QFileInfo>
#include <QString>

namespace Xmg {
inline QByteArray supplyPreference(const QString &path)
{
    const QFileInfo f(path);
    if (!f.isFile() || f.isSymLink() || f.size() > 48 || !f.isReadable()) return {};
    QFile file(path);
    return file.open(QIODevice::ReadOnly) ? file.read(49) : QByteArray();
}

inline QString supplyTarget(const QByteArray &config, const QByteArray &ac)
{
    if ((ac != "0" && ac != "1") || !config.endsWith('\n')) return {};
    const auto parts = config.chopped(1).split(' ');
    const auto valid = [](const QByteArray &value) {
        return value == "power-saver" || value == "balanced" || value == "performance";
    };
    if (parts.size() != 4 || parts[0] != "v1" || parts[1] != "1" ||
        !valid(parts[2]) || !valid(parts[3])) return {};
    return QString::fromLatin1(parts[ac == "1" ? 2 : 3]);
}

// Detect a stable edge, including one across sleep. New settings or a new
// session never count as a plug event. Require the same policy at both ends.
class Supply {
    QByteArray stable, candidate, policy;
    qint64 since = 0, last = -1;
public:
    void cancel(const QByteArray &ac)
    {
        if (ac == "1" || ac == "0") stable = ac;
        candidate.clear();
        policy.clear();
    }

    template<class Read>
    QString observe(qint64 now, const QByteArray &ac, Read config)
    {
        return observe(now, ac, config, [](const auto &){});
    }

    template<class Read, class Started>
    QString observe(qint64 now, const QByteArray &ac, Read config, Started started)
    {
        const bool gap = last < 0 || now < last || now - last > 3500;
        last = now;
        if (ac != "0" && ac != "1") {
            candidate.clear();
            return {};
        }
        if (stable.isEmpty() || stable == ac) {
            cancel(ac);
            return {};
        }
        if (gap || candidate != ac) {
            candidate = ac;
            since = now;
            policy = config();
            started(policy);
            return {};
        }
        if (now - since < 2500) return {};
        const auto target = policy == config() ? supplyTarget(policy, ac) : QString();
        cancel(ac);
        return target;
    }
};
} // namespace Xmg

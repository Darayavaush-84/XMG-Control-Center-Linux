#pragma once

#include <QByteArray>
#include <QList>
#include <QString>
#include <optional>

namespace Xmg {
enum class Mode { Balanced, Enthusiast, Overboost };
using Maybe = std::optional<Mode>;

struct Card {
    Maybe mode;
    bool switching = false;

    // The automatic worker and the indicator sample independently. A later
    // confirmation of the same key press must not erase the explanation.
    bool replaces(const Card &visible) const
    {
        return switching || !visible.switching || mode != visible.mode;
    }
};

inline QString label(Mode mode)
{
    switch (mode) {
    case Mode::Balanced: return QStringLiteral("Balanced");
    case Mode::Enthusiast: return QStringLiteral("Enthusiast");
    case Mode::Overboost: return QStringLiteral("Overboost");
    }
    return {};
}

inline Maybe parseMode(const QByteArray &s)
{
    if (s == "balanced") return Mode::Balanced;
    if (s == "enthusiast") return Mode::Enthusiast;
    if (s == "overboost") return Mode::Overboost;
    return {};
}

inline Maybe parseStatus(const QByteArray &s)
{
    const auto parts = s.trimmed().split(' ');
    if (parts.size() != 3 ||
        (parts[1] != "auto" && parts[1] != "boost" && parts[1] != "external" && parts[1] != "curve") ||
        (parts[2] != "rw" && parts[2] != "ro")) {
        return {};
    }
    return parseMode(parts[0]);
}

// A limit change only triggers a read. It never supplies the name on screen.
inline Maybe hint(const QByteArray &pl1, const QByteArray &pl2)
{
    if (pl1 == "35000000" && pl2 == "60000000") return Mode::Balanced;
    if (pl1 == "55000000" && pl2 == "80000000") return Mode::Enthusiast;
    if (pl1 == "120000000" && pl2 == "120000000") return Mode::Overboost;
    return {};
}

class Changes {
    Maybe last;
    Maybe candidate;
public:
    void reset() { last.reset(); candidate.reset(); }
    bool pending() const { return candidate.has_value(); }
    Maybe confirmed() const { return last; }
    Maybe pendingMode() const { return candidate; }
    Maybe observe(Maybe value)
    {
        if (!value) {
            candidate.reset();
            return {};
        }
        if (!last || value == last) {
            last = value;
            candidate.reset();
            return {};
        }
        if (value != candidate) {
            candidate = value;
            return {};
        }
        last = value;
        candidate.reset();
        return value;
    }
};
} // namespace Xmg

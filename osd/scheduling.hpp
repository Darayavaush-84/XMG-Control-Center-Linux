#pragma once

#include "monitor.hpp"
#include "supply.hpp"

namespace Xmg {
inline bool knownProfile(const QString &name)
{
    return name == "power-saver" || name == "balanced" || name == "performance";
}

// Hold at most one decision. Eligibility, the active Linux profile and the
// supply source must still match at dispatch. A late observation can permit a
// read retry, never a repeated write or an independent second target.
class Scheduler {
    struct Decision {
        Maybe mode;
        QString before, target;
        QByteArray ac, rule;
        qint64 due, expires;
    };
    std::optional<Decision> pending;
public:
    void cancel() { pending.reset(); }
    void cancelXmg() { if (pending && pending->mode) cancel(); }
    void changedExternally(const QString &active)
    {
        if (pending && pending->before != active) cancel();
    }
    bool hardware() const { return pending && pending->mode; }
    bool ready(qint64 now)
    {
        if (pending && now > pending->expires) cancel();
        return pending && now >= pending->due;
    }

    // True means that this event supersedes a pending AC policy. An
    // unrelated hardware change with sync off must leave that policy alone.
    bool changed(qint64 now, Maybe mode, const QByteArray &ac, const QByteArray &rule,
                 const QString &before, bool paired)
    {
        cancelXmg();
        if (paired) {
            cancel();
            return true;
        }
        const auto target = syncTarget(mode, mode, mode, ac, rule);
        if (target.isEmpty() || !knownProfile(before)) return false;
        pending = Decision{mode, before, target, ac, rule, now + 650, now + 3150};
        return true;
    }

    void supplied(qint64 now, const QByteArray &ac, const QByteArray &rule,
                  const QString &before)
    {
        if (hardware()) return;
        const auto target = supplyTarget(rule, ac);
        if (target.isEmpty() || !knownProfile(before)) return;
        pending = Decision{{}, before, target, ac, rule, now, now + 1500};
    }

    QString dispatch(qint64 now, const QString &active, const QByteArray &ac,
                     const QByteArray &rule, Maybe observed = {}, Maybe limits = {})
    {
        if (!ready(now)) return {};
        if (ac != pending->ac || rule != pending->rule || active != pending->before ||
            active == pending->target || (observed && pending->mode && observed != pending->mode)) {
            cancel();
            return {};
        }
        if (hardware() && syncTarget(pending->mode, observed, limits, ac, rule).isEmpty()) {
            // A sensor may be temporarily missing or settling. The separate
            // deadline and this delay cap both the age and cost of retries.
            pending->due = now + 240;
            return {};
        }
        const auto target = pending->target;
        cancel();
        return target;
    }
};

// Readback is an independent operation. Never replay a Set when a profile is
// slow to settle, the service disappears, or the user overrides the value.
class Confirmation {
    QString before, target;
    qint64 expires = 0;
public:
    enum class Result { Empty, Wait, Confirmed, Unconfirmed };
    void submitted(const QString &old, const QString &next, qint64 now)
    {
        before = old;
        target = next;
        expires = now + 900;
    }
    bool pending() const { return !target.isEmpty(); }
    Result check(const QString &active, qint64 now)
    {
        if (!pending()) return Result::Empty;
        const bool ok = now <= expires && active == target;
        if (!ok && now < expires && (active.isEmpty() || active == before)) return Result::Wait;
        target.clear();
        return ok ? Result::Confirmed : Result::Unconfirmed;
    }
};
}

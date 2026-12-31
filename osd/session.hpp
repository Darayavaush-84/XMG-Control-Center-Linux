#pragma once

#include "language.hpp"
#include "source.hpp"
#include "tray-notifier.hpp"
#include <QDebug>
#include <QSocketNotifier>
#include <QTimer>
#include <functional>
#include <utility>

namespace Xmg {
// Session glue is deliberately independent of the Wayland overlay. Both the
// visible notice and profile synchronization consume the same observations.
class ProfileSession final : public QObject {
    const Sensors &sensors;
    Messages &messages;
    const LinuxProfiles &profiles;
    TrayNotifier &tray;
    const QString opt, rules;
    const std::function<void(Maybe)> display;
    const std::function<qint64()> clock;
    QSocketNotifier receiver;
    QTimer timer, settle;
    Origin origin;
    Watch monitor;
    Supply supply;
    Scheduler schedule;
    Confirmation confirmation;
    QString softwareBefore, candidateBefore, supplyBefore;
    QByteArray lastPower, supplyRule;
    qint64 lastPoll = -1;

    QByteArray preference() const
    {
        const QFileInfo f(opt);
        if (!f.isFile() || f.isSymLink() || f.size() != 2) return {};
        QFile enabled(opt);
        return enabled.open(QIODevice::ReadOnly) ? enabled.read(3) : QByteArray();
    }

    void external(const QString &active)
    {
        // Preserve a later manual intent even if KDE returns to the original
        // value before the delayed check runs.
        schedule.changedExternally(active);
        if (candidateBefore != active) candidateBefore.clear();
        if (softwareBefore != active) softwareBefore.clear();
        if (supplyBefore != active) supplyBefore.clear();
    }

    void receive()
    {
        const auto now = clock();
        // A live writer can legitimately take longer than the initial lease.
        // Refresh only while the kernel confirms it still owns the file lock.
        if (origin.awaitingReply(now)) {
            if (messages.writerActive()) {
                origin.renew(now);
            } else {
                schedule.cancelXmg();
                origin.abandon(now);
            }
        }
        messages.receive(origin, now, [&](const NoticeFrame &frame) {
            if (frame.manualLinux()) {
                schedule.cancel();
                supply.cancel(sensors.powerSource());
                if (!frame.mode) origin.protect(monitor.pendingMode(), now);
            }
            if (frame.starts() && frame.mode) {
                schedule.cancelXmg();
                softwareBefore = !frame.manualLinux() && preference() == "1\n"
                              ? profiles.active() : QString();
            }
            if (frame.verb == "cancel" && frame.mode) schedule.cancelXmg();
        });
    }

    void verify()
    {
        if (!confirmation.pending()) return;
        const auto active = profiles.active();
        const auto result = confirmation.check(active, clock());
        if (result == Confirmation::Result::Confirmed) tray.observed(active);
        if (result == Confirmation::Result::Unconfirmed) qWarning().noquote() << message("osd_none");
    }

    void reset(qint64 now)
    {
        settle.stop();
        schedule.cancel();
        confirmation = Confirmation{};
        monitor = Watch{};
        if (!origin.busy(now)) origin.reset();
        softwareBefore.clear();
        candidateBefore.clear();
        display({});
    }

    void observeHardware(qint64 now, const QByteArray &power)
    {
        const auto first = monitor.pendingMode();
        const auto changed = monitor.poll(now, sensors.powerHint(), [&] {
            return sensors.status();
        });
        receive();
        const auto candidate = monitor.pendingMode();
        if (candidate && candidate != first) {
            schedule.cancelXmg();
            candidateBefore = origin.fromSoftware(candidate, now) ? softwareBefore
                : (power == "1" || power == "0") && preference() == "1\n" ? profiles.active() : QString();
        }
        const auto event = origin.select(changed, clock());
        if (event) display(event);
        if (!changed) return;
        tray.refresh();
        settle.stop();
        if (schedule.changed(clock(), changed, power, preference(), candidateBefore,
                             origin.explicitLinux(changed, clock()))) {
            supply.cancel(power);
            if (schedule.hardware() && timer.isActive()) settle.start(650);
        }
        candidateBefore.clear();
    }

    void observeSupply(qint64 now, const QByteArray &power)
    {
        const auto target = supply.observe(now, power, [&] { return supplyPreference(rules); },
            [&](const QByteArray &rule) {
                supplyRule = rule;
                supplyBefore = supplyTarget(rule, power).isEmpty() ? QString() : profiles.active();
            });
        if (!target.isEmpty()) schedule.supplied(now, power, supplyRule, supplyBefore);
    }

public:
    ProfileSession(const Sensors &s, Messages &m, const LinuxProfiles &p, TrayNotifier &t,
                   const QString &config, std::function<void(Maybe)> show,
                   std::function<qint64()> time = bootMs)
        : sensors(s), messages(m), profiles(p), tray(t), opt(config + "sync-profiles"),
          rules(config + "supply-profiles"), display(std::move(show)), clock(std::move(time)),
          receiver(messages.descriptor(), QSocketNotifier::Read)
    {
        settle.setSingleShot(true);
        settle.setTimerType(Qt::PreciseTimer);
        connect(&receiver, &QSocketNotifier::activated, this, &ProfileSession::receive);
        connect(&tray, &TrayNotifier::profileChanged, this, &ProfileSession::external);
        connect(&settle, &QTimer::timeout, this, &ProfileSession::dispatch);
        connect(&timer, &QTimer::timeout, this, &ProfileSession::poll);
    }

    void start()
    {
        timer.start(275);
        poll();
    }

    void dispatch()
    {
        const auto now = clock();
        if (now < lastPoll || now - lastPoll > 3500 || confirmation.pending() ||
            !schedule.ready(now)) return;
        receive();
        if (origin.busy(now) || !schedule.ready(now)) return;
        const auto observed = schedule.hardware() ? sensors.status(true) : Maybe{};
        const auto limits = schedule.hardware() && lastPower == "1" ? sensors.verifiedLimits() : Maybe{};
        const auto active = profiles.active();
        // Drain any application choice that arrived during the slow reads.
        receive();
        const auto ready = clock();
        if (origin.busy(ready) || ready < now || ready - now > 550 || messages.writerActive()) return;
        const auto target = schedule.dispatch(ready, active, sensors.powerSource(),
            schedule.hardware() ? preference() : supplyPreference(rules), observed, limits);
        if (target.isEmpty()) return;
        confirmation.submitted(active, target, ready);
        if (!profiles.request(target)) qWarning().noquote() << message("osd_fail");
        verify();
    }

    void poll()
    {
        const qint64 now = clock();
        const auto power = sensors.powerSource();
        receive();
        // The login helper may have started before this notifier existed.
        // Establish the initial controller baseline only after it has left.
        if (lastPoll < 0 && messages.writerActive()) return;
        if (lastPoll < 0 || now < lastPoll || now - lastPoll > 3500 || power != lastPower)
            reset(now);
        lastPoll = now;
        lastPower = power;
        observeHardware(now, power);
        observeSupply(now, power);
        verify();
        dispatch();
    }
};
}

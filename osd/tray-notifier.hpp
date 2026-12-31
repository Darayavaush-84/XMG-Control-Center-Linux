#pragma once

#include "linux-profile.hpp"
#include <QObject>

namespace Xmg {
// Event-driven tray updates. The notification neither launches the Control
// Center nor waits for it, and carries no profile or hardware command.
class TrayNotifier final : public QObject {
    Q_OBJECT
    QDBusConnection session;
    std::optional<LinuxProfiles> watcher;
    QString last;
public:
    explicit TrayNotifier(const QDBusConnection &connection) : session(connection) {}

    bool listen(QDBusConnection power)
    {
        watcher.emplace(power);
        return power.connect(LinuxProfiles::service(), LinuxProfiles::path(),
            QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("PropertiesChanged"),
            QStringLiteral("sa{sv}as"), this,
            SLOT(changed(QString,QVariantMap,QStringList)));
    }

    // No activity data or key codes cross the session bus.
    void refresh() const { notify(QStringLiteral("Refresh")); }
    void idleStarted() const { notify(QStringLiteral("IdleStarted")); }
    void resumed() const { notify(QStringLiteral("ActivityResumed")); }

private:
    void notify(const QString &method) const
    {
        const auto name = QStringLiteral("local.xmg.ControlCenter");
        auto m = QDBusMessage::createMethodCall(name, QStringLiteral("/local/xmg/ControlCenter"),
                                               name, method);
        m.setAutoStartService(false);
        m.setInteractiveAuthorizationAllowed(false);
        session.send(m);
    }

public:
    void observed(const QString &active)
    {
        if (active == last || !knownProfile(active)) return;
        last = active;
        Q_EMIT profileChanged(active);
        refresh();
    }
Q_SIGNALS:
    void profileChanged(const QString &active);
private Q_SLOTS:
    void changed(const QString &interface, const QVariantMap &values, const QStringList &invalidated)
    {
        if (interface != LinuxProfiles::service()) return;
        const auto value = values.value(QStringLiteral("ActiveProfile"));
        if (value.metaType().id() == QMetaType::QString) observed(value.toString());
        else if (watcher && invalidated.contains("ActiveProfile")) observed(watcher->active());
    }
};
}

#pragma once

#include "scheduling.hpp"
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusReply>
#include <QDBusVariant>

namespace Xmg {
// Keep the same service and property as the Control Center. Do not start a
// service, acquire interactive privileges or poll the bus while idle.
class LinuxProfiles {
    QDBusConnection bus;

    static QDBusMessage property(const QString &method)
    {
        auto m = QDBusMessage::createMethodCall(service(), path(),
            QStringLiteral("org.freedesktop.DBus.Properties"), method);
        m.setAutoStartService(false);
        m.setInteractiveAuthorizationAllowed(false);
        m << service() << QStringLiteral("ActiveProfile");
        return m;
    }
public:
    static QString service() { return QStringLiteral("org.freedesktop.UPower.PowerProfiles"); }
    static QString path() { return QStringLiteral("/org/freedesktop/UPower/PowerProfiles"); }
    explicit LinuxProfiles(const QDBusConnection &connection) : bus(connection) {}

    QString active() const
    {
        const QDBusReply<QDBusVariant> reply = bus.call(property("Get"), QDBus::Block, 180);
        if (!reply.isValid()) return {};
        const auto v = reply.value().variant();
        if (v.metaType().id() != QMetaType::QString) return {};
        const auto name = v.toString();
        return knownProfile(name) ? name : QString();
    }

    bool request(const QString &target) const
    {
        if (!knownProfile(target)) return false;
        auto m = property("Set");
        m << QVariant::fromValue(QDBusVariant(target));
        return bus.call(m, QDBus::Block, 350).type() == QDBusMessage::ReplyMessage;
    }
};
}

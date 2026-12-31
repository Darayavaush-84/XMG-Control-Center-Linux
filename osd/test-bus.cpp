// Real D-Bus messages on a private daemon only. No desktop or power service
// from the user's session is used, even when running this executable by hand.
#include "session.hpp"
#include <QTemporaryDir>
#include <QCoreApplication>
#include <QElapsedTimer>
#include <QProcess>
#include <QThread>
#include <cstdio>

using namespace Xmg;

#define REQUIRE(test) do { if (!(test)) { std::fprintf(stderr,"%s:%d: %s\n",__FILE__,__LINE__,#test); return 1; } } while (false)

class Subprocess final : public QProcess {
public:
    void stop()
    {
        if (state() == NotRunning) return;
        terminate();
        if (!waitForFinished(1500)) { kill(); waitForFinished(1000); }
    }
    ~Subprocess() override { stop(); }
};

class FakePower final : public QObject {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.freedesktop.UPower.PowerProfiles")
    Q_PROPERTY(QString ActiveProfile READ active WRITE request)
    QDBusConnection bus;
    QString current = QStringLiteral("balanced");
    QString pending;
    int writes = 0;
    void announce(const QString &name, const QVariant &value)
    {
        auto msg = QDBusMessage::createSignal(LinuxProfiles::path(),
            "org.freedesktop.DBus.Properties", "PropertiesChanged");
        msg << LinuxProfiles::service() << QVariantMap{{name,value}} << QStringList();
        bus.send(msg);
    }
public:
    explicit FakePower(const QDBusConnection &connection) : bus(connection) {}
    QString active() const { return current; }
    void request(const QString &v) { pending = v; ++writes; }
public Q_SLOTS:
    int Writes() const { return writes; }
    void Commit()
    {
        current = pending;
        announce("ActiveProfile", current);
    }
    void Noise()
    {
        announce("Profiles", current);
        announce("ActiveProfile", "boost");
        announce("ActiveProfile", current);
    }
    void Reset()
    {
        current = "balanced";
        auto msg = QDBusMessage::createSignal(LinuxProfiles::path(),
            "org.freedesktop.DBus.Properties", "PropertiesChanged");
        msg << LinuxProfiles::service() << QVariantMap() << QStringList{"ActiveProfile"};
        bus.send(msg);
    }
    void Override()
    {
        current = "power-saver";
        announce("ActiveProfile", current);
    }
};

class FakeTray final : public QObject {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "local.xmg.ControlCenter")
public:
    int count = 0;
public Q_SLOTS:
    void Refresh() { ++count; }
};

template <class Predicate>
bool until(Predicate predicate, qint64 limit)
{
    QElapsedTimer timer;
    timer.start();
    while (!predicate() && timer.elapsed() < limit) {
        QCoreApplication::processEvents();
        QThread::msleep(1);
    }
    return predicate();
}

bool put(const QString &path, const QByteArray &v)
{
    if (!QDir().mkpath(QFileInfo(path).path())) return false;
    QFile file(path);
    return file.open(QIODevice::WriteOnly | QIODevice::Truncate) && file.write(v) == v.size();
}

template<class Call, class Writes>
int sessionScenario(const LinuxProfiles &profiles, TrayNotifier &notifier, FakeTray &tray,
                    Call call, Writes writes)
{
    QTemporaryDir tmp("/tmp/xmg-ipc-XXXXXX");
    REQUIRE(tmp.isValid());
    const QString root = tmp.path();
    const QString config = root + "/config/";
    const QString ac = root + "/class/power_supply/AC0/online";
    const QString rapl = root + "/class/powercap/intel-rapl:0/";
    const QString bus = root + "/bus/wmi/drivers/xmg-e20/";
    const QString status = bus + "ABBC0F6F-8EA1-11D1-00A0-C90629100000-11/xmg_status";
    const QString module = root + "/module/xmg_e20";
    const auto set = [&](const QByteArray &name, const QByteArray &longTerm, const QByteArray &shortTerm) {
        return put(status, name + " auto rw\n") &&
               put(rapl + "constraint_0_power_limit_uw", longTerm) &&
               put(rapl + "constraint_1_power_limit_uw", shortTerm);
    };
    REQUIRE(put(config+"sync-profiles", "1\n"));
    REQUIRE(put(config+"supply-profiles", "v1 1 performance power-saver\n"));
    REQUIRE(put(ac, "1\n") && put(rapl+"enabled", "1\n"));
    REQUIRE(put(rapl+"name", "package-0\n"));
    REQUIRE(put(rapl+"constraint_0_name", "long_term\n"));
    REQUIRE(put(rapl+"constraint_1_name", "short_term\n"));
    REQUIRE(set("balanced", "35000000", "60000000"));
    REQUIRE(QDir().mkpath(module) && QFile::link(module,bus+"module"));
    Messages listener;
    REQUIRE(listener.openAt(root));
    const Sensors sensors(root);
    qint64 now = 0;
    QList<Mode> shown;
    ProfileSession monitor(sensors, listener, profiles, notifier, config,
        [&](Maybe value) { if (value) shown.push_back(*value); }, [&]{return now;});
    const auto poll = [&](int t) { now = t; monitor.poll(); };
    const auto fire = [&](int t) { now = t; monitor.dispatch(); };
    const auto action = [&](const QString &name) {
        return call(name).type() == QDBusMessage::ReplyMessage;
    };

    // The notifier joins an already running login. It must not mistake the
    // tail end of the command for a new hardware press.
    QFile owner(root + "/xmg-profile-write.lock");
    REQUIRE(owner.open(QIODevice::ReadWrite | QIODevice::NewOnly));
    REQUIRE(owner.setPermissions(QFile::ReadOwner | QFile::WriteOwner));
    REQUIRE(!flock(owner.handle(), LOCK_EX | LOCK_NB) && listener.writerActive());
    poll(0);
    REQUIRE(set("enthusiast", "55000000", "80000000"));
    owner.close();
    REQUIRE(!listener.writerActive());
    poll(275);
    poll(550);
    REQUIRE(shown.isEmpty() && writes() == 1);

    // C01 in the full event loop. Two external selections return to the
    // original value before the old timer expires. The delayed Set must die.
    REQUIRE(set("overboost", "120000000", "120000000"));
    poll(825);
    poll(1100);
    REQUIRE((shown == QList<Mode>{Mode::Overboost}));
    REQUIRE(until([&]{return tray.count == 5;},1200));
    REQUIRE(action("Override") && until([&]{return tray.count == 6;},1200));
    REQUIRE(action("Reset") && until([&]{return tray.count == 7;},1200));
    fire(1750);
    REQUIRE(writes() == 1 && profiles.active() == "balanced");

    // C03, first settle sees a missing PL2. Only a fresh coherent read may
    // start a single Set. A successful D-Bus response precedes actual change.
    REQUIRE(set("balanced", "35000000", "60000000"));
    poll(1900);
    poll(2175);
    fire(2825);
    REQUIRE(writes() == 1);
    REQUIRE(set("overboost", "120000000", "120000000"));
    poll(3000);
    poll(3275);
    REQUIRE(put(rapl+"constraint_1_power_limit_uw", ""));
    fire(3925);
    REQUIRE(writes() == 1);
    REQUIRE(put(rapl+"constraint_1_power_limit_uw", "120000000"));
    poll(4200);
    REQUIRE(writes() == 2 && profiles.active() == "balanced");
    poll(4475);
    REQUIRE(writes() == 2 && action("Commit"));
    poll(4750);
    REQUIRE(profiles.active() == "performance" && writes() == 2);

    // C04 and C05, power changes and a hardware selection while sync is off.
    REQUIRE(put(ac,"0"));
    poll(5000);
    poll(7499);
    REQUIRE(writes() == 2);
    poll(7500);
    REQUIRE(writes() == 3 && action("Commit"));
    poll(7775);
    REQUIRE(profiles.active() == "power-saver");
    REQUIRE(put(config+"sync-profiles", "0\n") && put(ac,"1"));
    poll(8000);
    REQUIRE(set("enthusiast", "55000000", "80000000"));
    poll(8275);
    poll(8550);
    poll(10499);
    REQUIRE(writes() == 3);
    poll(10500);
    REQUIRE(writes() == 4 && action("Commit"));
    poll(10775);
    REQUIRE(profiles.active() == "performance");

    // C06, a resume establishes fresh XMG and AC timing baselines.
    const auto previous = shown;
    REQUIRE(set("balanced", "35000000", "60000000") && put(ac,"0"));
    poll(60000);
    poll(62499);
    REQUIRE(writes() == 4 && previous == shown);
    poll(62500);
    REQUIRE(writes() == 5 && action("Commit"));
    poll(62775);
    REQUIRE(previous == shown && profiles.active() == "power-saver");
    // C02. The real Rust sender keeps a reservation while the simulated
    // authentication spans nine seconds. The paired Linux choice still wins.
    REQUIRE(put(config+"sync-profiles", "1\n") && put(ac, "1"));
    poll(63000);
    poll(65500);
    REQUIRE(writes() == 6 && action("Commit"));
    poll(65775);
    REQUIRE(profiles.active() == "performance");
    Subprocess app;
    auto env = QProcessEnvironment::systemEnvironment();
    env.insert("XDG_RUNTIME_DIR", root);
    app.setProcessEnvironment(env);
    app.setProcessChannelMode(QProcess::ForwardedErrorChannel);
    app.start(QCoreApplication::arguments()[1], {"paired"});
    REQUIRE(until([&]{return app.canReadLine();},1800));
    REQUIRE(app.readLine().trimmed() == "reserved" && listener.writerActive());
    for (int t : {66000, 68500, 71000, 73500, 75200}) poll(t);
    REQUIRE(app.write("finish\n") == 7);
    REQUIRE(until([&]{return app.state() == QProcess::NotRunning;},1800));
    REQUIRE(app.exitCode() == 0 && !listener.writerActive());
    REQUIRE(set("enthusiast", "55000000", "80000000"));
    poll(75300);
    poll(75575);
    fire(76225);
    REQUIRE(previous == shown && profiles.active() == "performance" && writes() == 6);
    // A real supply edge selects the saved Linux policy first. The next
    // confirmed button press wins even though both modes share 50/50 W.
    REQUIRE(put(ac, "0") && set("balanced", "50000000", "50000000"));
    poll(77000);
    poll(79500);
    REQUIRE(writes() == 7 && action("Commit"));
    poll(79775);
    REQUIRE(profiles.active() == "power-saver");
    REQUIRE(set("overboost", "50000000", "50000000"));
    poll(81100);
    poll(81400);
    fire(82050);
    REQUIRE(writes() == 8 && action("Commit"));
    poll(82325);
    REQUIRE(profiles.active() == "performance");
    REQUIRE(set("enthusiast", "50000000", "50000000"));
    poll(83000);
    poll(83300);
    fire(83950);
    REQUIRE(writes() == 9 && action("Commit"));
    poll(84225);
    REQUIRE(profiles.active() == "balanced");
    std::puts("Integrated session: startup overlap, two manual changes, missing PL2, AC/battery, resume and delayed preset verified");
    return 0;
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    if (argc == 2 && app.arguments()[1] == "--fake") {
        const auto address = qEnvironmentVariable("XMG_PRIVATE_TEST_ADDRESS");
        REQUIRE(address.startsWith("unix:"));
        auto service = QDBusConnection::connectToBus(address, "fake-power");
        FakePower fake(service);
        REQUIRE(service.registerService(LinuxProfiles::service()));
        REQUIRE(service.registerObject(LinuxProfiles::path(), &fake,
            QDBusConnection::ExportAllProperties | QDBusConnection::ExportAllSlots));
        std::puts("ready");
        std::fflush(stdout);
        return app.exec();
    }
    REQUIRE(argc == 2);
    Subprocess daemon;
    daemon.start("/usr/bin/dbus-daemon", {"--session", "--nofork", "--nosyslog", "--print-address=1"});
    REQUIRE(daemon.waitForReadyRead(3000));
    const auto address = QString::fromUtf8(daemon.readLine().trimmed());
    REQUIRE(address.startsWith("unix:"));
    REQUIRE(address != qEnvironmentVariable("DBUS_SESSION_BUS_ADDRESS"));
    auto power = QDBusConnection::connectToBus(address, "test-power");
    auto session = QDBusConnection::connectToBus(address, "test-tray");
    auto listener = QDBusConnection::connectToBus(address, "test-receiver");
    REQUIRE(power.isConnected() && session.isConnected() && listener.isConnected());
    const LinuxProfiles profiles(power);
    REQUIRE(profiles.active().isEmpty());
    REQUIRE(!profiles.request("balanced"));
    TrayNotifier notification(session);
    REQUIRE(notification.listen(power));
    notification.refresh(); // an absent tray is never started
    FakeTray tray;
    REQUIRE(listener.registerService("local.xmg.ControlCenter"));
    REQUIRE(listener.registerObject("/local/xmg/ControlCenter", &tray, QDBusConnection::ExportAllSlots));

    Subprocess server;
    auto environment = QProcessEnvironment::systemEnvironment();
    environment.insert("XMG_PRIVATE_TEST_ADDRESS", address);
    server.setProcessEnvironment(environment);
    server.setProcessChannelMode(QProcess::ForwardedErrorChannel);
    server.start(app.applicationFilePath(), {"--fake"});
    REQUIRE(server.waitForReadyRead(3000));
    REQUIRE(server.readLine().trimmed() == "ready");
    auto call = [&](const QString &name) {
        auto msg = QDBusMessage::createMethodCall(LinuxProfiles::service(), LinuxProfiles::path(),
                                                 LinuxProfiles::service(), name);
        msg.setAutoStartService(false);
        return power.call(msg, QDBus::Block, 1000);
    };
    auto writes = [&] {
        QDBusReply<int> reply = call("Writes");
        return reply.isValid() ? reply.value() : -1;
    };
    REQUIRE(profiles.active() == "balanced");
    REQUIRE(!profiles.request("boost") && writes() == 0);
    REQUIRE(profiles.request("performance") && writes() == 1);
    Confirmation confirm;
    confirm.submitted("balanced", "performance", 100);
    REQUIRE(confirm.check(profiles.active(), 150) == Confirmation::Result::Wait);
    REQUIRE(call("Commit").type() == QDBusMessage::ReplyMessage);
    REQUIRE(until([&]{ return tray.count >= 1; }, 1200));
    REQUIRE(confirm.check(profiles.active(), 250) == Confirmation::Result::Confirmed);
    notification.observed("performance"); // independent readback is not a second event
    REQUIRE(call("Noise").type() == QDBusMessage::ReplyMessage);
    REQUIRE(!until([&]{ return tray.count > 1; }, 80));
    REQUIRE(call("Override").type() == QDBusMessage::ReplyMessage);
    REQUIRE(until([&]{ return tray.count == 2; }, 1200));
    REQUIRE(profiles.active() == "power-saver" && writes() == 1);
    notification.refresh(); // verified XMG event has no Linux payload
    REQUIRE(until([&]{ return tray.count == 3; }, 1200));
    REQUIRE(call("Reset").type() == QDBusMessage::ReplyMessage);
    REQUIRE(until([&]{ return tray.count == 4; }, 1200));
    REQUIRE(!sessionScenario(profiles, notification, tray, call, writes));
    server.stop();
    REQUIRE(profiles.active().isEmpty());
    std::puts("Private bus: delayed readback, manual override and tray updates with duplicate filtering");
    return 0;
}

#include "test-bus.moc"

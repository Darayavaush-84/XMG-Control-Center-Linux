#include "monitor.hpp"
#include "source.hpp"
#include <QCoreApplication>
#include <QProcess>
#include <QSocketNotifier>
#include <QTemporaryDir>
#include <QTimer>
#include <cstdio>

using namespace Xmg;

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    QTemporaryDir tmp("/tmp/xmg-ipc-XXXXXX");
    Messages listener;
    if (argc != 2 || !tmp.isValid() || !listener.openAt(tmp.path())) return 1;
    Origin origin;
    QList<QByteArray> events, ids;
    QList<Maybe> notices;
    listener.switching = [&](Maybe mode) { notices.push_back(mode); };
    QProcess client;
    auto env = QProcessEnvironment::systemEnvironment();
    env.insert("XDG_RUNTIME_DIR", tmp.path());
    client.setProcessEnvironment(env);
    client.setProcessChannelMode(QProcess::ForwardedChannels);
    QSocketNotifier receiver(listener.descriptor(), QSocketNotifier::Read);
    QObject::connect(&receiver, &QSocketNotifier::activated, &app, [&] {
        listener.receive(origin, bootMs(), [&](const NoticeFrame &frame) {
            ids.push_back(frame.id);
            events.push_back(frame.verb + " " + frame.target);
        });
    });
    QObject::connect(&client, &QProcess::finished, &app, [&](int rc, QProcess::ExitStatus status) {
        app.exit(status == QProcess::NormalExit ? rc : 2);
    });
    QTimer::singleShot(12000, &app, [&] { client.kill(); app.exit(3); });
    client.start(app.arguments()[1], QStringList{});
    if (app.exec()) return 4;
    const QList<QByteArray> expected = {"begin enthusiast", "ok enthusiast",
        "paired overboost", "cancel overboost", "linux -", "ok -"};
    if (events != expected || origin.busy(bootMs())) return 5;
    if (notices != QList<Maybe>{Mode::Overboost, Maybe{}}) return 8;
    for (int i = 0; i < 6; i += 2)
        if (ids[i].size() != 16 || ids[i] != ids[i+1] || ids.count(ids[i]) != 2) return 6;
    if (!QDir(tmp.path()).entryList({".xmgr-*"}, QDir::Hidden | QDir::System).isEmpty()) return 7;
    std::puts("3 coordinated Rust operations, 6 matching Qt acknowledgements, exclusive login verified across processes");
    return 0;
}

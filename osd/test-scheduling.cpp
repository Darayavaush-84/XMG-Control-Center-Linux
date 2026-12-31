#include "scheduling.hpp"
#include "source.hpp"
#include <QCoreApplication>
#include <array>
#include <cstdio>
#include <cstdlib>

using namespace Xmg;
#define CHECK(expr) do { if (!(expr)) { std::fprintf(stderr, "%s:%d: %s\n",__FILE__,__LINE__,#expr); std::exit(1); } } while (false)

namespace {
using M = Mode;
const QByteArray enabled{"1\n"};
const QByteArray disabled{"0\n"};
const QByteArray policy{"v1 1 performance power-saver\n"};

void manualOverride()
{
    // C01. A later selection from KDE must remain in effect after the timer.
    Scheduler s;
    CHECK(s.changed(550, M::Overboost, "1", enabled, "balanced", false));
    CHECK(!s.ready(800));
    CHECK(s.dispatch(1200, "power-saver", "1", enabled, M::Overboost, M::Overboost).isEmpty());
    CHECK(s.dispatch(1500, "balanced", "1", enabled, M::Overboost, M::Overboost).isEmpty());
    CHECK(s.changed(2000, M::Overboost, "1", enabled, "balanced", false));
    CHECK(s.dispatch(2649, "balanced", "1", enabled, M::Overboost, M::Overboost).isEmpty());
    CHECK(s.dispatch(2650, "balanced", "1", enabled, M::Overboost, M::Overboost) == "performance");
    CHECK(s.dispatch(2651, "balanced", "1", enabled, M::Overboost, M::Overboost).isEmpty());
    // An explicit choice also suppresses a pending change to the same value.
    CHECK(s.changed(3000, M::Overboost, "1", enabled, "balanced", false));
    s.cancel();
    CHECK(s.dispatch(3650, "balanced", "1", enabled, M::Overboost, M::Overboost).isEmpty());
}

void pairing()
{
    // C02. A slow authentication, old replies, duplicate starts and duplicate
    // completions cannot turn an explicit preset into an implicit command.
    const QByteArray id = "0123456789abcdef";
    const auto request = QByteArray("v2 ") + id + " paired overboost";
    const auto result = QByteArray("v2 ") + id + " ok overboost";
    CHECK(request.size() < 64);
    Origin origin;
    int accepted = 0;
    auto receive = [&](const QByteArray &msg, qint64 now) {
        const auto frame = NoticeFrame::parse(msg);
        return frame && origin.accept(*frame, now, [&](const auto &){ ++accepted; });
    };
    CHECK(!receive(result, 0));
    CHECK(receive(request, 1));
    CHECK(receive(request, 2));
    CHECK(accepted == 1 && origin.busy(9100));
    CHECK(!receive("v2 0123456789abcdef begin overboost", 450));
    CHECK(!receive("v2 0123456789abcdef ok balanced", 500));
    CHECK(!receive("v2 eeeeeeeeeeeeeeee ok overboost", 600));
    CHECK(!receive("ok overboost", 700));
    CHECK(receive(result, 9400));
    CHECK(receive(result, 9500));
    CHECK(!origin.busy(9600));
    CHECK(!receive("v2 0123456789abcdef cancel overboost", 9600));
    CHECK(!receive(request, 9600));
    CHECK(!origin.select(M::Overboost, 9600));
    CHECK(origin.fromSoftware(M::Overboost, 9600));
    CHECK(origin.explicitLinux(M::Overboost, 9600));
    CHECK(!origin.explicitLinux(M::Overboost, 9800));
    CHECK(accepted == 2);
    // When the application selects Linux before the hardware settles, use the
    // explicit value even if no profile name was visible when it was sent.
    origin.message("v2 fffffffffffffffe begin balanced", 11000);
    origin.message("v2 fffffffffffffffe ok balanced", 11400);
    origin.message("v2 0000000000000001 linux -", 11500);
    origin.message("v2 0000000000000001 ok -", 11600);
    CHECK(origin.explicitLinux(M::Balanced, 11800));

    // The writer vanished without a final reply. Do not retain its hold or
    // adopt a delayed Linux consequence of the uncertain operation.
    origin.message("v2 0000000000000002 begin overboost", 12000);
    CHECK(!origin.awaitingReply(13499));
    CHECK(origin.awaitingReply(13500));
    origin.abandon(13500);
    CHECK(!origin.busy(13500));
    CHECK(origin.explicitLinux(M::Overboost, 13550));
    CHECK(!origin.explicitLinux(M::Overboost, 13600));

    // A longer prompt must not act like an abandoned writer when the
    // kernel lock is still held by the client.
    origin.message("v2 0000000000000003 paired enthusiast", 14000);
    CHECK(origin.awaitingReply(104000));
    origin.renew(104000);
    CHECK(origin.busy(165000));
    CHECK(origin.fromSoftware(M::Enthusiast, 165000));
    origin.message("v2 0000000000000003 ok enthusiast", 165000);
    CHECK(!origin.busy(165100));
    CHECK(origin.explicitLinux(M::Enthusiast, 165500));

    for (const auto &bad : {"", "v2 1111111111111111 linux balanced",
        "v2 1111111111111111 paired -", "v2 0123456789abcdef ok xmg",
        "v2 0000000000000000 oops overboost", "v2 abc ok overboost",
        "v2 11111111111111z1 begin overboost", "v2 0123456789abcdef cancel",
        "v2  0123456789abcdef ok balanced", "ok -", "v1 0123456789abcdef ok balanced"})
        CHECK(!NoticeFrame::parse(bad));
    CHECK(!NoticeFrame::parse(QByteArray(64, 'x')));
}

void settling()
{
    // C03. The hardware is stable before the power limits. No new transition
    // arrives, therefore the original decision must be rechecked once.
    Scheduler s;
    CHECK(s.changed(550, M::Overboost, "1", enabled, "balanced", false));
    CHECK(s.dispatch(1200, "balanced", "1", enabled, M::Overboost, {}).isEmpty());
    CHECK(!s.ready(1439));
    CHECK(s.dispatch(1450, "balanced", "1", enabled, M::Overboost, M::Overboost) == "performance");
    for (int i=1; i<=200; ++i)
        CHECK(s.dispatch(1450 + 275*i, "balanced", "1", enabled, M::Overboost, M::Overboost).isEmpty());
    CHECK(s.changed(0, M::Enthusiast, "1", enabled, "performance", false));
    CHECK(s.dispatch(650, "performance", "1", enabled, M::Enthusiast, {}).isEmpty());
    CHECK(s.dispatch(3151, "performance", "1", enabled, M::Enthusiast, M::Enthusiast).isEmpty());
    CHECK(s.changed(0, M::Enthusiast, "1", enabled, "performance", false));
    CHECK(s.dispatch(650, "performance", "1", enabled, M::Overboost, {}).isEmpty());
    CHECK(s.dispatch(1100, "performance", "1", enabled, M::Enthusiast, M::Enthusiast).isEmpty());
}

void supplyEdges()
{
    // C04, C05, C06. Rebase the sensor at resume, independently remember the
    // AC edge, measure a fresh 2.5 seconds and avoid erasing it while sync is off.
    Supply supply;
    Watch watch;
    Scheduler s;
    int captures = 0;
    auto observe = [&](int t, const QByteArray &power) {
        return supply.observe(t, power, [&] { return policy; },
            [&](const QByteArray &same) { CHECK(same == policy); ++captures; });
    };
    CHECK(!watch.poll(0, M::Balanced, []() -> Maybe { return M::Balanced; }));
    CHECK(observe(0, "1").isEmpty());
    CHECK(!watch.poll(50000, M::Overboost, []() -> Maybe { return M::Overboost; }));
    CHECK(observe(50000, "0").isEmpty());
    CHECK(observe(52499, "0").isEmpty());
    CHECK(observe(52500, "0") == "power-saver");
    CHECK(captures == 1);
    s.supplied(52500, "0", policy, "balanced");
    CHECK(s.dispatch(52500, "balanced", "0", policy) == "power-saver");
    CHECK(observe(54000, "1").isEmpty());
    if (s.changed(54500, M::Enthusiast, "1", disabled, "power-saver", false))
        supply.cancel("1");
    CHECK(observe(56500, "1") == "performance");
    CHECK(captures == 2);
    s.supplied(56500, "1", policy, "power-saver");
    CHECK(!s.changed(56600, M::Balanced, "1", disabled, "power-saver", false));
    CHECK(s.dispatch(56600, "power-saver", "1", policy) == "performance");

    CHECK(observe(60000, "0").isEmpty());
    CHECK(observe(110000, "0").isEmpty());
    CHECK(observe(112499, "0").isEmpty());
    CHECK(observe(112500, "0") == "power-saver");
    CHECK(captures == 4);
    s.supplied(112500, "0", policy, "performance");
    CHECK(s.dispatch(112500, "balanced", "0", policy).isEmpty());
    s.supplied(113000, "1", policy, "balanced");
    CHECK(s.dispatch(113000, "balanced", "0", policy).isEmpty());
    s.supplied(114000, "1", policy, "balanced");
    CHECK(s.dispatch(114000, "balanced", "1", "v1 0 performance power-saver\n").isEmpty());
}

void results()
{
    using R = Confirmation::Result;
    Confirmation c;
    CHECK(c.check("balanced",0) == R::Empty);
    c.submitted("balanced","performance", 100);
    CHECK(c.check("balanced", 200) == R::Wait);
    CHECK(c.check({}, 500) == R::Wait);
    CHECK(c.check("performance", 800) == R::Confirmed);
    CHECK(c.check("performance", 900) == R::Empty);
    c.submitted("balanced","performance", 2000);
    CHECK(c.check("power-saver", 2200) == R::Unconfirmed);
    CHECK(c.check("performance", 2300) == R::Empty);
    c.submitted("balanced","performance", 3000);
    CHECK(c.check("balanced", 3900) == R::Unconfirmed);
    c.submitted("balanced","performance", 4000);
    CHECK(c.check("performance",54000) == R::Unconfirmed);
}

void matrix()
{
    const std::array<Maybe,4> modes{M::Balanced, M::Enthusiast, M::Overboost, Maybe{}};
    const QStringList profiles{"balanced", "performance", "power-saver", "", "bogus"};
    int cases = 0, commands = 0;
    for (const auto &initial : {"0","1"})
    for (const auto &changed : modes)
    for (const auto &observed : modes)
    for (const auto &limits : modes)
    for (const auto &before : profiles)
    for (const auto &active : profiles)
    for (const auto &power : {"0","1",""})
    for (const auto &rule : {"1\n","0\n","1",""})
    for (const auto &paired : {false,true})
    for (auto t : {649,650,3150,3151,50000}) {
        Scheduler s;
        s.changed(0, changed, initial, enabled, before, paired);
        const auto command = s.dispatch(t, active, power, rule, observed, limits);
        const auto target = changed == M::Overboost ? "performance" : "balanced";
        const bool eligible = changed && changed == observed &&
              (QByteArray(initial) == "0" || changed == limits) &&
              !paired && QByteArray(power) == initial && QByteArray(rule) == "1\n" &&
              (before == "power-saver" || before == "performance" || before == "balanced") &&
              active == before && target != active && t >= 650 && t <= 3150;
        CHECK(command == (eligible ? QString(target) : QString()));
        commands += !command.isEmpty();
        ++cases;
    }
    std::printf("%d decisions, %d permitted, no unexpected or missing writes\n", cases, commands);
    CHECK(cases == 384000 && commands == 60);
}
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    manualOverride();
    pairing();
    settling();
    supplyEdges();
    results();
    matrix();
    return 0;
}

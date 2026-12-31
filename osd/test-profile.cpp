#include "language.hpp"
#include "monitor.hpp"
#include "source.hpp"
#include "supply.hpp"
#include <QCoreApplication>
#include <QTemporaryDir>
#include <cstdio>
#include <cstdlib>

using namespace Xmg;
#define CHECK(expr) do { if (!(expr)) { std::fprintf(stderr, "%s:%d: %s\n",__FILE__,__LINE__,#expr); std::exit(1); } } while (false)

void writeTest(const QString &path, const QByteArray &v)
{
    CHECK(QDir().mkpath(QFileInfo(path).path()));
    QFile file(path);
    CHECK(file.open(QIODevice::WriteOnly | QIODevice::Truncate));
    CHECK(file.write(v) == v.size());
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    CHECK(matchLocale("it_IT.UTF-8") == "it");
    CHECK(matchLocale("fr:it-CH:en") == "fr");
    CHECK(matchLocale("en_US:it") == "en");
    CHECK(matchLocale("C.UTF-8") == "en");
    CHECK(matchLocale("de_DE") == "de");
    CHECK(matchLocale("zz:es_MX") == "es");
    CHECK(matchLocale("no_NO") == "nb");
    CHECK(matchLocale("nn_NO") == "nb");
    CHECK(matchLocale("zz_ZZ") == "en");
    CHECK(!catalogs().isEmpty());
    for (auto catalog : catalogs())
        for (auto key : {"osd_usage", "osd_wayland", "osd_fail", "osd_none", "osd_busy", "ui_xmg_profile",
                         "osd_manual_change", "osd_auto_off", "osd_auto_on", "osd_auto_detail"})
            CHECK(!catalog.value("messages").toObject().value(key).toString().isEmpty());
    const Card normal{Mode::Overboost}, manual{Mode::Overboost, true}, resumed{{}, true};
    CHECK(manual.replaces(normal));
    CHECK(!normal.replaces(manual));
    CHECK(Card{Mode::Balanced}.replaces(manual));
    CHECK(resumed.replaces(manual));
    CHECK(normal.replaces(resumed));
    using M=Mode;
    CHECK(parseStatus("balanced curve rw") == M::Balanced);
    {
        Supply supply;
        QByteArray conf = "v1 1 performance power-saver\n";
        const auto poll = [&](int t, const QByteArray &ac) {
            return supply.observe(t, ac, [&] { return conf; });
        };
        CHECK(supplyTarget(conf, "1") == "performance");
        CHECK(supplyTarget(conf, "0") == "power-saver");
        for (auto bad : {"", "v1 1 performance saver\n", "v1 0 balanced performance\n",
                         "v1 1 balanced balanced", "v1 1 turbo balanced\n",
                         "v1 1 balanced\n balanced\n", "v1 1 balanced performance\nextra\n"}) {
            CHECK(supplyTarget(bad, "1").isEmpty());
            CHECK(supplyTarget(bad, "0").isEmpty());
        }
        CHECK(poll(0, "1").isEmpty());
        CHECK(poll(150, "0").isEmpty());
        CHECK(poll(600, "1").isEmpty());
        CHECK(poll(1800, "0").isEmpty());
        CHECK(poll(4299, "0").isEmpty());
        CHECK(poll(4300, "0") == "power-saver");
        CHECK(poll(7000, "0").isEmpty());
        CHECK(poll(7250, "1").isEmpty());
        CHECK(poll(10000, "").isEmpty());
        CHECK(poll(11000, "1").isEmpty());
        CHECK(poll(13500, "1") == "performance");
        CHECK(poll(45000, "0").isEmpty());
        CHECK(poll(48000, "0") == "power-saver");
        CHECK(poll(48200, "1").isEmpty());
        conf = "v1 1 balanced power-saver\n";
        CHECK(poll(51000, "1").isEmpty());
        CHECK(poll(54000, "1").isEmpty());
        CHECK(poll(55100, "0").isEmpty());
        supply.cancel("0");
        CHECK(poll(58000, "0").isEmpty());
        CHECK(poll(62000, "1").isEmpty());
        CHECK(poll(62200, "1").isEmpty());
        CHECK(poll(71000, "1").isEmpty());
        CHECK(poll(74000, "1") == "balanced");
    }
    for (Mode m : {M::Balanced, M::Enthusiast, M::Overboost}) {
        const auto key=label(m).toLower().toLatin1();
        CHECK(parseMode(key)==m);
        CHECK(parseStatus(key+" auto rw\n")==m);
        CHECK(parseStatus(key+" boost ro")==m);
        CHECK(parseStatus(key+" external rw")==m);
    }
    for (auto bad : {"", "balanced", "unknown auto rw", "overboost auto", "balanced auto rw extra",
                     "balanced manual rw", "turbo boost rw", "enthusiast auto xy"}) {
        CHECK(!parseStatus(bad));
    }
    CHECK(hint("35000000","60000000")==M::Balanced);
    CHECK(hint("55000000","80000000")==M::Enthusiast);
    CHECK(hint("120000000","120000000")==M::Overboost);
    CHECK(!hint("35000001","60000000"));
    CHECK(!hint("35000000","80000000"));
    CHECK(!hint("",""));

    Changes state;
    CHECK(!state.observe({}));
    CHECK(!state.observe(M::Balanced));
    CHECK(!state.observe(M::Overboost));
    CHECK(!state.observe({}));
    CHECK(!state.observe(M::Overboost));
    CHECK(state.observe(M::Overboost)==M::Overboost);
    CHECK(!state.observe(M::Overboost));
    CHECK(!state.observe(M::Balanced));
    CHECK(!state.observe(M::Enthusiast));
    CHECK(state.observe(M::Enthusiast)==M::Enthusiast);
    CHECK(!state.observe(parseStatus("enthusiast boost rw")));
    CHECK(!state.observe(parseStatus("enthusiast auto rw")));
    CHECK(!state.observe(M::Balanced));
    CHECK(state.observe(M::Balanced)==M::Balanced);

    Watch watch;
    int reads=0;
    Maybe sensor=M::Balanced;
    const auto test=[&](int t,Maybe power){
        return watch.poll(t,power,[&]{++reads;return sensor;});
    };
    CHECK(!test(0,M::Balanced));
    for (int i=1;i<=35;++i) CHECK(!test(i*275,M::Balanced));
    CHECK(reads==1);
    // Changed power limits, unchanged controller. No false OSD.
    CHECK(!test(10000,M::Enthusiast));
    CHECK(!test(10275,M::Enthusiast));
    CHECK(!test(10550,M::Balanced));
    sensor=M::Overboost;
    CHECK(!test(10825,M::Overboost));
    CHECK(test(11100,M::Overboost)==M::Overboost);
    CHECK(!test(11375,M::Overboost));
    sensor=M::Enthusiast;
    CHECK(!test(11650,M::Enthusiast));
    CHECK(test(11925,M::Enthusiast)==M::Enthusiast);
    sensor=M::Balanced;
    CHECK(!test(12200,M::Balanced));
    CHECK(test(12475,M::Balanced)==M::Balanced);
    sensor=M::Overboost;
    CHECK(!test(50000,M::Overboost)); // resume establishes a fresh baseline
    CHECK(!test(50275,M::Overboost));
    sensor=M::Balanced;
    CHECK(!test(50550,{}));
    CHECK(test(50825,{})==M::Balanced); // no powercap available
    sensor.reset();
    CHECK(!test(51100,M::Enthusiast));
    CHECK(!test(51375,M::Enthusiast));
    CHECK(!test(51650,M::Enthusiast));
    sensor=M::Enthusiast;
    CHECK(!test(51925,M::Enthusiast)); // driver returns, no startup toast

    Origin origin;
    origin.message("begin enthusiast", 100);
    origin.message("ok enthusiast", 700);
    CHECK(!origin.select(M::Enthusiast, 800));
    CHECK(origin.select(M::Balanced, 900) == M::Balanced);
    CHECK(origin.select(M::Overboost, 1000) == M::Overboost);
    origin.message("begin balanced", 1100);
    CHECK(!origin.select(M::Balanced, 1500));
    origin.message("ok balanced", 1600);
    CHECK(!origin.select({}, 3400));
    origin.message("begin enthusiast", 3500);
    origin.message("cancel enthusiast", 3900);
    CHECK(origin.select(M::Enthusiast, 4100) == M::Enthusiast);
    origin.message("begin overboost", 4200);
    CHECK(!origin.select(M::Overboost, 4400));
    CHECK(origin.select({}, 5700) == M::Overboost);
    origin.message("ok overboost", 5800);
    CHECK(origin.select(M::Overboost, 8200) == M::Overboost);
    origin.message("ok bogus", 8500);
    CHECK(!origin.select({}, 9000));
    origin.message("paired balanced", 9100);
    CHECK(origin.explicitLinux(M::Balanced, 9200));
    CHECK(!origin.explicitLinux(M::Balanced, 9400));
    origin.message("paired balanced", 9500);
    CHECK(!origin.explicitLinux(M::Overboost, 9600));
    origin.message("paired balanced", 9700);
    origin.message("cancel balanced", 9800);
    CHECK(!origin.explicitLinux(M::Balanced, 9900));

    QTemporaryDir tmp("/tmp/xmg-profile-XXXXXX");
    CHECK(tmp.isValid());
    const auto root=tmp.path();
    {
        Messages listener;
        CHECK(listener.openAt(root));
        const auto address = QFile::encodeName(root + "/xmg-profile-osd.sock");
        sockaddr_un endpoint{};
        endpoint.sun_family = AF_UNIX;
        CHECK(address.size() < qsizetype(sizeof(endpoint.sun_path)));
        std::memcpy(endpoint.sun_path,address.constData(),size_t(address.size())+1);
        const int sender = socket(AF_UNIX,SOCK_DGRAM | SOCK_CLOEXEC,0);
        CHECK(sender >= 0);
        const auto message=[&](const QByteArray &data) {
            CHECK(sendto(sender,data.constData(),size_t(data.size()),0,
                         reinterpret_cast<sockaddr *>(&endpoint),sizeof(endpoint))==data.size());
        };
        Origin source;
        int notices = 0;
        listener.switching = [&](Maybe) { ++notices; };
        message("auto-on overboost");
        message("auto-off -");
        message("auto-off balanced extra");
        message("auto-off wrong");
        listener.receive(source, 0);
        CHECK(notices == 0);
        message("v2 aabbccddaabbccdd paired overboost");
        message(QByteArray(256, 'x'));
        listener.receive(source,1);
        CHECK(!source.busy(2));
        CHECK(!source.explicitLinux(M::Overboost,2));
        message("begin overboost");
        message("ok overboost");
        listener.receive(source,100);
        CHECK(!source.select(M::Overboost,500));
        CHECK(source.select(M::Enthusiast,800)==M::Enthusiast);
        message("begin balanced");
        listener.receive(source,1200);
        CHECK(!source.select(M::Balanced,1450));
        message("ok balanced");
        listener.receive(source,1750);
        CHECK(!source.select({},3200));
        CHECK(source.select(M::Overboost,3500)==M::Overboost);
        close(sender);
    }
    CHECK(!QFileInfo::exists(root + "/xmg-profile-osd.sock"));
    writeTest(root + "/xmg-profile-osd.sock","unrelated");
    { Messages listener; CHECK(!listener.openAt(root)); }
    CHECK(readLine(root + "/xmg-profile-osd.sock")=="unrelated");
    const auto board=root+"/class/dmi/id/";
    const auto cap=root+"/class/powercap/intel-rapl:0/";
    const auto bus=root+"/bus/wmi/drivers/xmg-e20/";
    const auto device=bus+"ABBC0F6F-8EA1-11D1-00A0-C90629100000-";
    const auto module=root+"/module/xmg_e20";
    Sensors mock(root);
    CHECK(!mock.isE20() && !mock.status() && !mock.powerHint());
    writeTest(board+"product_name","XMG NEO (CML/E20)\n");
    writeTest(board+"board_name","GMxMPxW\n");
    writeTest(board+"bios_version","N.1.06\n");
    writeTest(board+"ec_firmware_release","1.18\n");
    CHECK(mock.isE20());
    writeTest(board+"ec_firmware_release","1.19\n");
    CHECK(!mock.isE20());
    writeTest(cap+"constraint_0_power_limit_uw","55000000\n");
    writeTest(cap+"constraint_1_power_limit_uw","80000000\n");
    CHECK(mock.powerHint()==M::Enthusiast);
    CHECK(!mock.verifiedLimits());
    writeTest(cap+"name","package-0\n");
    writeTest(cap+"enabled","1\n");
    writeTest(cap+"constraint_0_name","long_term\n");
    writeTest(cap+"constraint_1_name","short_term\n");
    CHECK(mock.verifiedLimits()==M::Enthusiast);
    writeTest(cap+"enabled","0\n");
    CHECK(!mock.verifiedLimits());
    writeTest(cap+"enabled","1\n");
    writeTest(cap+"constraint_1_name","long_term\n");
    CHECK(!mock.verifiedLimits());
    writeTest(cap+"constraint_1_name","short_term\n");
    writeTest(device+"11/xmg_status","enthusiast auto rw\n");
    CHECK(!mock.status());
    CHECK(QDir().mkpath(module));
    CHECK(QFile::link(module,bus+"module"));
    CHECK(mock.status()==M::Enthusiast);
    CHECK(mock.status(true)==M::Enthusiast);
    writeTest(device+"11/xmg_status","enthusiast boost rw\n");
    CHECK(!mock.status(true));
    writeTest(device+"11/xmg_status","enthusiast auto ro\n");
    CHECK(!mock.status(true));
    writeTest(device+"11/xmg_status","enthusiast auto rw\n");
    for (Mode m : {M::Balanced, M::Enthusiast, M::Overboost}) {
        CHECK(syncTarget(m,m,m,"1","1\n") == (m==M::Overboost ? "performance":"balanced"));
        CHECK(syncTarget(m,m,{},"0","1\n") == (m==M::Overboost ? "performance":"balanced"));
        CHECK(syncTarget(m,{},{},"0","1\n").isEmpty());
        CHECK(syncTarget(m,m,{},"","1\n").isEmpty());
        CHECK(syncTarget(m,m,m,"1","0\n").isEmpty());
        CHECK(syncTarget(m,m,m,"1",{}).isEmpty());
        CHECK(syncTarget(m,m,m,"1","1\nextra").isEmpty());
        CHECK(syncTarget(m,{},m,"1","1\n").isEmpty());
        CHECK(syncTarget(m,m,{},"1","1\n").isEmpty());
        CHECK(syncTarget({},m,m,"1","1\n").isEmpty());
    }
    CHECK(syncTarget(M::Balanced,M::Overboost,M::Balanced,"1","1\n").isEmpty());
    CHECK(syncTarget(M::Balanced,M::Balanced,M::Overboost,"1","1\n").isEmpty());
    writeTest(device+"12/xmg_status","enthusiast auto rw\n");
    CHECK(!mock.status());
    std::puts("OK: sensor validation, profile changes, debounce, interruptions and resume.");
}

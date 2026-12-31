#include "language.hpp"
// XMG profile display for a KDE Plasma Wayland session.
#include "session.hpp"

#include <LayerShellQt/Window>
#include <KIdleTime>
#include <QFontMetrics>
#include <QGuiApplication>
#include <QImage>
#include <QLockFile>
#include <QPainter>
#include <QRasterWindow>
#include <QStandardPaths>
#include <QSurfaceFormat>
#include <QTimer>
#include <cstdio>
#include <cstring>

using namespace Xmg;

namespace {
constexpr int durationMs = 2000;
constexpr int offset = 26;

QFont typeface(int pixels = 30)
{
    QFont font = QGuiApplication::font();
    font.setPixelSize(pixels);
    font.setWeight(pixels == 16 ? QFont::Normal : QFont::Medium);
    return font;
}

struct CardText {
    int pixels;
    QString text;
    QColor color;
};

QList<CardText> lines(Card card)
{
    const QColor heading(250, 250, 251), detail(209, 218, 228), accent(115, 207, 255);
    if (!card.mode)
        return {{20, message("osd_auto_on"), accent}, {16, message("osd_auto_detail"), detail}};
    if (card.switching)
        return {{26, label(*card.mode), heading}, {16, message("osd_manual_change"), detail},
                {16, message("osd_auto_off"), accent}};
    return {{30, label(*card.mode), heading}};
}

QSize cardSize(const QList<CardText> &rows)
{
    int w = 0, h = 0;
    for (const auto &row : rows) {
        const QFontMetrics fm(typeface(row.pixels));
        w = qMax(w, fm.horizontalAdvance(row.text));
        h += fm.height() + 4;
    }
    if (rows.size() == 1) {
        const QFontMetrics fm(typeface());
        for (Mode m : {Mode::Balanced, Mode::Enthusiast, Mode::Overboost})
            w = qMax(w, fm.horizontalAdvance(label(m)));
        return {qMax(227, w + 60), qMax(74, fm.height() + 30)};
    }
    return {w + 48, h + 28};
}

void paintCard(QPainter &p, const QSize &size, const QList<CardText> &rows)
{
    const QRect r(QPoint(0, 0), size);
    p.setCompositionMode(QPainter::CompositionMode_Source);
    p.fillRect(r, Qt::transparent);
    p.setCompositionMode(QPainter::CompositionMode_SourceOver);
    p.setRenderHint(QPainter::Antialiasing);
    p.setBrush(QColor(19, 21, 25, 238));
    p.setPen(QPen(QColor(255, 255, 255, 38), 1.0));
    p.drawRoundedRect(QRectF(r).adjusted(.5, .5, -.5, -.5), 7, 7);
    int y = 16;
    for (const auto &row : rows) {
        p.setFont(typeface(row.pixels));
        p.setPen(row.color);
        const auto height = p.fontMetrics().height();
        const QRect area = rows.size() == 1 ? r : QRect(0, y, size.width(), height);
        p.drawText(area, Qt::AlignCenter | Qt::TextSingleLine, row.text);
        y += height + 4;
    }
}

class Notice final : public QRasterWindow {
    Card current{Mode::Balanced};
    QList<CardText> rows = lines(current);
    QTimer timeout;
public:
    Notice()
    {
        setTitle(message("ui_xmg_profile"));
        setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::NoDropShadowWindowHint |
                 Qt::WindowDoesNotAcceptFocus | Qt::WindowTransparentForInput);
        QSurfaceFormat fmt = format();
        fmt.setAlphaBufferSize(8);
        setFormat(fmt);
        resize(cardSize(rows));

        using Layer = LayerShellQt::Window;
        auto *layer = Layer::get(this);
        layer->setScope(QStringLiteral("xmg-profile-osd"));
        layer->setLayer(Layer::LayerOverlay);
        layer->setAnchors(Layer::Anchors{Layer::AnchorTop, Layer::AnchorLeft});
        layer->setMargins(QMargins(offset, offset, 0, 0));
        layer->setDesiredSize(size());
        layer->setKeyboardInteractivity(Layer::KeyboardInteractivityNone);
        layer->setActivateOnShow(false);
        layer->setExclusiveZone(0);
        layer->setCloseOnDismissed(false);
        layer->setWantsToBeOnActiveScreen(true);
        timeout.setSingleShot(true);
        timeout.setTimerType(Qt::PreciseTimer);
        connect(&timeout, &QTimer::timeout, this, &QWindow::hide);
    }

    void present(Card card)
    {
        if (isVisible() && !card.replaces(current)) return;
        current = card;
        rows = lines(card);
        const QSize desired = cardSize(rows);
        LayerShellQt::Window::get(this)->setDesiredSize(desired);
        resize(desired);
        if (!isVisible()) show();
        update();
        timeout.start(card.switching ? 4000 : durationMs);
    }
protected:
    void paintEvent(QPaintEvent *) override
    {
        QPainter p(this);
        paintCard(p, size(), rows);
    }
};
}

int main(int argc, char **argv)
{
    if (argc == 2 && !std::strcmp(argv[1], "--version")) {
        std::puts("xmg-profile-osd " XMG_VERSION);
        return 0;
    }
    if (argc == 2 && !std::strcmp(argv[1], "--check-catalogs")) {
        QCoreApplication app(argc, argv);
        if (catalogs().isEmpty()) return 1;
        for (const auto &catalog : catalogs()) {
            const auto texts = catalog.value("messages").toObject();
            for (const auto *key : {"osd_manual_change", "osd_auto_off", "osd_auto_on", "osd_auto_detail"})
                if (texts.value(key).toString().trimmed().isEmpty()) return 1;
        }
        std::printf("%d catalogs\n", int(catalogs().size()));
        return 0;
    }
    QGuiApplication app(argc, argv);
    QGuiApplication::setApplicationVersion(QStringLiteral(XMG_VERSION));
    QGuiApplication::setApplicationName(QStringLiteral("xmg-profile-osd"));
    QGuiApplication::setDesktopFileName(QStringLiteral("xmg-profile-osd"));
    QGuiApplication::setQuitOnLastWindowClosed(false);
    const auto args = app.arguments();
    const bool preview = args.size() == 3 && args[1] == "--preview";
    const bool render = args.size() == 4 && args[1] == "--render";
    Card example{};
    if (render || preview) {
        auto value = args[2].toLower().toLatin1();
        if (value == "auto-on") example.switching = true;
        else {
            if (value.startsWith("manual-")) {
                example.switching = true;
                value.remove(0, 7);
            }
            example.mode = parseMode(value);
            if (!example.mode) example.switching = false;
        }
    }
    if (args.size() > 1 && !example.mode && !example.switching) {
        std::fprintf(stderr, "%s\n", qUtf8Printable(message("osd_usage")));
        return 2;
    }
    if (render) {
        const auto rows = lines(example);
        QImage image(cardSize(rows), QImage::Format_ARGB32_Premultiplied);
        QPainter painter(&image);
        paintCard(painter, image.size(), rows);
        painter.end();
        QFile out(args[3]);
        if (!out.open(QIODevice::WriteOnly | QIODevice::NewOnly)) return 3;
        return image.save(&out, "PNG") ? 0 : 3;
    }
    if (app.platformName() != "wayland") {
        std::fprintf(stderr, "%s\n", qUtf8Printable(message("osd_wayland")));
        return 4;
    }
    if (preview) {
        Notice window;
        window.present(example);
        QTimer::singleShot((example.switching ? 4000 : durationMs) + 300, Qt::PreciseTimer, &app, &QCoreApplication::quit);
        return app.exec();
    }

    const Sensors sensors;
    if (!sensors.isE20()) return 0;
    const auto runtime = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);
    if (runtime.isEmpty()) return 5;
    QLockFile lock(runtime + "/xmg-profile-osd.lock");
    lock.setStaleLockTime(0);
    if (!lock.tryLock(0)) return lock.error() == QLockFile::LockFailedError ? 0 : 5;
    Messages messages;
    if (!messages.openAt(runtime)) return 6;
    Notice window;
    messages.switching = [&](Maybe mode) { window.present({mode, true}); };
    const auto config = QStandardPaths::writableLocation(QStandardPaths::ConfigLocation)
                        + "/xmg-control-center/";
    const auto system = QDBusConnection::systemBus();
    const LinuxProfiles profiles(system);
    TrayNotifier tray(QDBusConnection::sessionBus());
    tray.listen(system);
    // Take one positive lighting sample before the EC idle timeout. KDE
    // reports the first activity even if the screen is still locked.
    auto *idle = KIdleTime::instance();
    const int idleId = idle->addIdleTimeout(60000);
    QObject::connect(idle, &KIdleTime::timeoutReached, &tray, [idle, idleId, &tray](int id, int) {
        if (id != idleId) return;
        tray.idleStarted();
        idle->catchNextResumeEvent();
    });
    QObject::connect(idle, &KIdleTime::resumingFromIdle, &tray, &TrayNotifier::resumed);
    ProfileSession session(sensors, messages, profiles, tray, config, [&](Maybe mode) {
        if (mode) window.present({mode});
        else window.hide();
    });
    session.start();
    return app.exec();
}

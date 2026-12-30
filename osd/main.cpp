#include "language.hpp"
// XMG profile display for a KDE Plasma Wayland session.
#include "session.hpp"

#include <LayerShellQt/Window>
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

QFont typeface()
{
    QFont font = QGuiApplication::font();
    font.setPixelSize(30);
    font.setWeight(QFont::Medium);
    return font;
}

QSize cardSize()
{
    const QFontMetrics fm(typeface());
    int w = 0;
    for (Mode m : {Mode::Balanced, Mode::Enthusiast, Mode::Overboost})
        w = qMax(w, fm.horizontalAdvance(label(m)));
    return {qMax(227, w + 60), qMax(74, fm.height() + 30)};
}

void paintCard(QPainter &p, const QSize &size, Mode mode)
{
    const QRect r(QPoint(0, 0), size);
    p.setCompositionMode(QPainter::CompositionMode_Source);
    p.fillRect(r, Qt::transparent);
    p.setCompositionMode(QPainter::CompositionMode_SourceOver);
    p.setRenderHint(QPainter::Antialiasing);
    p.setBrush(QColor(19, 21, 25, 238));
    p.setPen(QPen(QColor(255, 255, 255, 38), 1.0));
    p.drawRoundedRect(QRectF(r).adjusted(.5, .5, -.5, -.5), 7, 7);
    p.setFont(typeface());
    p.setPen(QColor(250, 250, 251));
    p.drawText(r, Qt::AlignCenter | Qt::TextSingleLine, label(mode));
}

class Notice final : public QRasterWindow {
    Mode mode = Mode::Balanced;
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
        resize(cardSize());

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

    void present(Mode value)
    {
        mode = value;
        if (!isVisible()) show();
        update();
        timeout.start(durationMs);
    }
protected:
    void paintEvent(QPaintEvent *) override
    {
        QPainter p(this);
        paintCard(p, size(), mode);
    }
};
}

int main(int argc, char **argv)
{
    if (argc == 2 && !std::strcmp(argv[1], "--version")) {
        std::puts("xmg-profile-osd " XMG_VERSION);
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
    Maybe example;
    if (render || preview) example = parseMode(args[2].toLower().toLatin1());
    if (args.size() > 1 && !example) {
        std::fprintf(stderr, "%s\n", qUtf8Printable(message("osd_usage")));
        return 2;
    }
    if (render) {
        QImage image(cardSize(), QImage::Format_ARGB32_Premultiplied);
        QPainter painter(&image);
        paintCard(painter, image.size(), *example);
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
        window.present(*example);
        QTimer::singleShot(durationMs + 300, Qt::PreciseTimer, &app, &QCoreApplication::quit);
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
    const auto config = QStandardPaths::writableLocation(QStandardPaths::ConfigLocation)
                        + "/xmg-control-center/";
    const auto system = QDBusConnection::systemBus();
    const LinuxProfiles profiles(system);
    TrayNotifier tray(QDBusConnection::sessionBus());
    tray.listen(system);
    ProfileSession session(sensors, messages, profiles, tray, config, [&](Maybe mode) {
        if (mode) window.present(*mode);
        else window.hide();
    });
    session.start();
    return app.exec();
}

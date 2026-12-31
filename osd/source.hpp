#pragma once

#include "profile.hpp"
#include <QFile>
#include <algorithm>
#include <cstddef>
#include <cstring>
#include <cerrno>
#include <fcntl.h>
#include <functional>
#include <sys/file.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>

namespace Xmg {
// Receipt-only protocol. The sender names the XMG mode being authenticated.
// No packet contains an action, a path or a target Linux power profile.
struct NoticeFrame {
    QByteArray id, verb, target;
    Maybe mode;
    bool starts() const { return verb == "paired" || verb == "begin" || verb == "linux"; }
    bool manualLinux() const { return verb == "linux" || verb == "paired"; }

    static std::optional<NoticeFrame> parse(const QByteArray &msg)
    {
        if (msg.size() >= 64) return {};
        auto parts = msg.split(' ');
        QByteArray id;
        if (parts.size() == 4 && parts.takeFirst() == "v2") {
            id = parts.takeFirst();
            if (id.size() != 16 || !std::all_of(id.cbegin(), id.cend(), [](char c){
                return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
            })) return {};
        }
        // A 0.3 GUI may still be running. Do not send it a reply.
        if (parts.size() != 2) return {};
        NoticeFrame frame{id, parts[0], parts[1], parseMode(parts[1])};
        if (!frame.starts() && frame.verb != "ok" && frame.verb != "cancel") return {};
        const bool linuxOnly = frame.target == "-" && !id.isEmpty();
        if (frame.starts() && (frame.verb == "linux") != linuxOnly) return {};
        if (!linuxOnly && !frame.mode) return {};
        return frame;
    }
};

// A profile click can make exactly the same transition as the button. Preserve
// the source during authentication. The post-confirmation window starts at
// the *result*, regardless of the duration of the password prompt.
class Origin {
    static constexpr qint64 reservationMs = 120000;
    static constexpr qint64 abandonedAfterMs = 1500;
    // Cover one ordinary slow hardware check (15 s) plus confirmation.
    static constexpr qint64 confirmationMs = 16500;
    Maybe fromApp, paired, delayed, software;
    qint64 pairedUntil = 0, until = 0, due = 0, softwareUntil = 0;
    bool awaiting = false;
    QByteArray ticket, pendingVerb, pendingTarget, completed, completion, resultTarget;
    qint64 ticketUntil = 0;

    void update(const NoticeFrame &frame, qint64 now)
    {
        const auto mode = frame.mode;
        if (frame.verb == "linux") {
            if (software && now <= softwareUntil) {
                paired = software;
                pairedUntil = softwareUntil;
            }
        } else if (frame.starts()) {
            paired = frame.verb == "paired" ? mode : Maybe{};
            fromApp = software = mode;
            awaiting = true;
            until = pairedUntil = softwareUntil = now + reservationMs;
        } else if (frame.verb == "ok" && mode) {
            fromApp = mode;
            awaiting = false;
            until = now + 2200;
            if (paired == mode) pairedUntil = now + confirmationMs;
            if (software == mode) softwareUntil = now + confirmationMs;
            if (delayed == mode) {
                delayed.reset();
                fromApp.reset();
            }
        } else if (frame.verb == "cancel" && mode && fromApp == mode) {
            fromApp.reset();
            awaiting = false;
            paired.reset();
            software.reset();
            due = now;
        }
    }

public:
    void reset() { *this = Origin{}; }
    bool busy(qint64 now) const { return !ticket.isEmpty() && now <= ticketUntil; }
    bool awaitingReply(qint64 now) const
    {
        return !ticket.isEmpty() && now >= ticketUntil - reservationMs + abandonedAfterMs;
    }
    void renew(qint64 now)
    {
        if (ticket.isEmpty()) return;
        ticketUntil = now + reservationMs;
        if (awaiting && fromApp) {
            until = ticketUntil;
            if (software == fromApp) softwareUntil = ticketUntil;
            if (paired == fromApp) pairedUntil = ticketUntil;
        }
    }
    void abandon(qint64 now)
    {
        // The writer vanished before its final receipt. Suppress a delayed
        // consequence of that uncertain transition, not the next user choice.
        protect(software, now);
        awaiting = false;
        until = now + 2200;
        softwareUntil = now + 3500;
        ticket.clear();
    }
    bool fromSoftware(Maybe mode, qint64 now) const {
        return mode && mode == software && now <= softwareUntil;
    }
    void protect(Maybe candidate, qint64 now) {
        if (!candidate) return;
        paired = candidate;
        pairedUntil = now + 3500;
    }

    template<class Changed>
    bool accept(const NoticeFrame &frame, qint64 now, Changed changed)
    {
        if (frame.id.isEmpty()) {
            if (busy(now)) return false;
        } else if (frame.starts()) {
            if (frame.id == completed) return false;
            if (busy(now) && frame.id == ticket) return pendingTarget == frame.target && pendingVerb == frame.verb;
            // Each client holds the same nonblocking write lock. A different
            // sender supersedes an orphaned reservation after a process exit.
            ticket = frame.id;
            pendingVerb = frame.verb;
            pendingTarget = frame.target;
            ticketUntil = now + reservationMs;
        } else {
            if (frame.id == completed)
                return frame.verb == completion && frame.target == resultTarget;
            if (!busy(now) || frame.id != ticket || frame.target != pendingTarget) return false;
            completed = ticket;
            completion = frame.verb;
            resultTarget = frame.target;
            ticket.clear();
        }
        update(frame, now);
        changed(frame);
        return true;
    }

    void message(const QByteArray &msg, qint64 now)
    {
        if (auto frame = NoticeFrame::parse(msg)) accept(*frame, now, [](auto &){});
    }

    bool explicitLinux(Maybe changed, qint64 now)
    {
        if (!changed) return false;
        const bool skip = changed == paired && now <= pairedUntil;
        paired.reset();
        software.reset();
        return skip;
    }

    Maybe select(Maybe changed, qint64 now)
    {
        if (now > until) fromApp.reset();
        if (changed) {
            delayed.reset();
            if (changed == fromApp) {
                if (awaiting) {
                    // A hardware press in the middle of a password prompt is
                    // still valid if no software command gets confirmed.
                    delayed = changed;
                    due = now + 1200;
                } else {
                    fromApp.reset();
                }
                return {};
            }
            if (!awaiting) fromApp.reset();
            return changed;
        }
        if (delayed && now >= due) {
            const auto result = delayed;
            delayed.reset();
            return result;
        }
        return {};
    }
};

// The caller holds the session lock. Only a stale socket owned by this user
// may be replaced. Acknowledgements go only to a bound, matching reply socket
// in the same private directory, never to an arbitrary user-supplied path.
class Messages {
    int fd = -1;
    QByteArray path, replyPrefix, writeLock;
    bool validSender(const sockaddr_un &sender, socklen_t len, const QByteArray &id) const
    {
        const auto address = replyPrefix + id;
        return sender.sun_family == AF_UNIX &&
            address.size() < qsizetype(sizeof(sender.sun_path)) &&
            len == offsetof(sockaddr_un, sun_path) + size_t(address.size()) + 1 &&
            !std::memcmp(sender.sun_path, address.constData(), size_t(address.size()) + 1);
    }
public:
    // Display-only messages are independent of write reservations and ACKs.
    // A mode means the automatic worker yielded to that external selection.
    std::function<void(Maybe)> switching;
    Messages() = default;
    Messages(const Messages &) = delete;
    Messages &operator=(const Messages &) = delete;
    ~Messages()
    {
        if (fd >= 0) {
            close(fd);
            unlink(path.constData());
        }
    }
    int descriptor() const { return fd; }
    // Only consulted while establishing the initial baseline, recovering from a
    // lost completion, or dispatching a decision. No file traffic when idle.
    bool writerActive() const
    {
        const auto f = open(writeLock.constData(), O_RDONLY | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW);
        if (f < 0) return errno != ENOENT;
        struct stat st{};
        const bool active = fstat(f, &st) || !S_ISREG(st.st_mode) || st.st_uid != geteuid()
                         || (st.st_mode & 0077) != 0 || flock(f, LOCK_SH | LOCK_NB);
        close(f);
        return active;
    }

    bool openAt(const QString &dir)
    {
        const auto base = QFile::encodeName(dir);
        struct stat st{};
        if (fd >= 0 || lstat(base.constData(), &st) || !S_ISDIR(st.st_mode) ||
            st.st_uid != geteuid() || (st.st_mode & 0077) != 0) return false;
        path = base + "/xmg-profile-osd.sock";
        replyPrefix = base + "/.xmgr-";
        writeLock = base + "/xmg-profile-write.lock";
        sockaddr_un addr{};
        addr.sun_family = AF_UNIX;
        if (path.size() >= qsizetype(sizeof(addr.sun_path)) ||
            replyPrefix.size() + 16 >= qsizetype(sizeof(addr.sun_path))) return false;
        if (!lstat(path.constData(), &st)) {
            if (!S_ISSOCK(st.st_mode) || st.st_uid != geteuid() || unlink(path.constData())) return false;
        }
        std::memcpy(addr.sun_path, path.constData(), size_t(path.size()) + 1);
        const int opened = socket(AF_UNIX, SOCK_DGRAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
        if (opened < 0) return false;
        if (bind(opened, reinterpret_cast<sockaddr *>(&addr), sizeof(addr)) < 0) {
            close(opened);
            return false;
        }
        fd = opened;
        return true;
    }

    template<class Changed>
    void receive(Origin &origin, qint64 now, Changed changed)
    {
        for (int i=0; i<24; ++i) {
            char buffer[64];
            sockaddr_un sender{};
            auto *address = reinterpret_cast<sockaddr *>(&sender);
            socklen_t len = sizeof(sender);
            const auto n = recvfrom(fd, buffer, sizeof(buffer), MSG_DONTWAIT | MSG_TRUNC, address, &len);
            if (n < 0) break;
            if (n == 0 || n >= ssize_t(sizeof(buffer))) continue;
            const QByteArray packet(buffer, n);
            if (packet == "auto-on -") {
                if (switching) switching({});
                continue;
            }
            if (packet.startsWith("auto-off ")) {
                const auto mode = parseMode(packet.mid(9));
                if (mode && switching) switching(mode);
                continue;
            }
            const auto frame = NoticeFrame::parse(packet);
            if (!frame || (!frame->id.isEmpty() && !validSender(sender, len, frame->id))) continue;
            const auto accepted = origin.accept(*frame, now, changed);
            if (!frame->id.isEmpty()) {
                const auto reply = QByteArray(accepted ? "ack " : "reject ") + frame->id + " " + frame->verb;
                sendto(fd, reply.constData(), size_t(reply.size()), MSG_DONTWAIT | MSG_NOSIGNAL, address, len);
            }
        }
    }

    void receive(Origin &origin, qint64 now)
    {
        receive(origin, now, [](auto &){});
    }
};
} // namespace Xmg

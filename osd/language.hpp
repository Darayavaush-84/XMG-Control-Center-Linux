#pragma once
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMap>
#include <QStandardPaths>

namespace Xmg {
// Keep the public profile identifiers intact. Only display messages are translated.
inline const QMap<QString, QJsonObject> &catalogs()
{
    static const auto all = [] {
        QMap<QString, QJsonObject> result;
        const QDir folder(":/locales");
        for (const auto &name : folder.entryList({"*.json"}, QDir::Files)) {
            QFile file(folder.filePath(name));
            if (file.open(QIODevice::ReadOnly))
                result.insert(name.chopped(5), QJsonDocument::fromJson(file.readAll()).object());
        }
        return result;
    }();
    return all;
}

inline QString matchLocale(const QByteArray &list)
{
    for (const auto &locale : list.split(':')) {
        auto base = locale.trimmed().toLower();
        for (char separator : {'_', '-', '.', '@'}) {
            const auto at = base.indexOf(separator);
            if (at >= 0) base.truncate(at);
        }
        if (base == "c" || base == "posix") return "en";
        const auto code = QString::fromLatin1(base);
        if (catalogs().contains(code)) return code;
        for (auto it = catalogs().cbegin(); it != catalogs().cend(); ++it)
            if (it.value().value("aliases").toArray().contains(code)) return it.key();
    }
    return "en";
}

inline QString message(const char *id)
{
    const auto code = []() -> QString {
        QFile prefs(QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation)
                    + "/xmg-control-center/interface.json");
        if (QFileInfo(prefs).isFile() && !QFileInfo(prefs).isSymLink() &&
            prefs.size() <= 512 && prefs.open(QIODevice::ReadOnly)) {
            const auto choice = QJsonDocument::fromJson(prefs.read(513)).object().value("language").toString();
            if (catalogs().contains(choice)) return choice;
        }
        for (auto key : {"LC_ALL", "LANGUAGE", "LC_MESSAGES", "LANG"}) {
            const auto value = qgetenv(key).trimmed();
            if (!value.isEmpty()) return matchLocale(value);
        }
        return "en";
    }();
    return catalogs().value(code).value("messages").toObject().value(id).toString();
}
}

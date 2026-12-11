#pragma once

#include <QMap>
#include <QMutex>
#include <QPixmap>
#include <QQuickImageProvider>
#include <QString>

class PlatformIconProvider : public QQuickImageProvider {
public:
    PlatformIconProvider();

    void registerPlatformIcon(const QString& platformId, const QString& iconPath);
    QPixmap requestPixmap(const QString& id, QSize* size, const QSize& requestedSize) override;

private:
    QPixmap loadIconForPath(const QString& platformId, const QString& iconPath, const QSize& targetSize) const;
    QPixmap paintFallbackBadge(const QString& platformId, const QSize& targetSize) const;

    mutable QMutex m_mutex;
    QMap<QString, QString> m_iconPaths;
};

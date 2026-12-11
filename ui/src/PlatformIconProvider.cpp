#include "PlatformIconProvider.h"

#include <QFileIconProvider>
#include <QFileInfo>
#include <QFont>
#include <QIcon>
#include <QImage>
#include <QLibrary>
#include <QMutexLocker>
#include <QPainter>
#include <QPainterPath>
#include <QtMath>

#ifdef Q_OS_WIN
#include <windows.h>
#endif

PlatformIconProvider::PlatformIconProvider()
    : QQuickImageProvider(QQuickImageProvider::Pixmap) {}

void PlatformIconProvider::registerPlatformIcon(const QString& platformId, const QString& iconPath) {
    QMutexLocker locker(&m_mutex);
    if (!iconPath.isEmpty()) {
        m_iconPaths.insert(platformId, iconPath);
    }
}

QPixmap PlatformIconProvider::requestPixmap(const QString& id, QSize* size, const QSize& requestedSize) {
    // Strip optional cache-buster query string like "antigravity?v=1"
    const int qIdx = id.indexOf('?');
    const QString platformId = (qIdx >= 0) ? id.left(qIdx) : id;

    QString iconPath;
    {
        QMutexLocker locker(&m_mutex);
        iconPath = m_iconPaths.value(platformId);
    }

    const int w = requestedSize.width() > 0 ? requestedSize.width() : 64;
    const int h = requestedSize.height() > 0 ? requestedSize.height() : 64;
    const QSize targetSize(w, h);

    QPixmap pm = loadIconForPath(platformId, iconPath, targetSize);
    if (pm.isNull()) {
        pm = paintFallbackBadge(platformId, targetSize);
    }

    if (size) {
        *size = pm.size();
    }
    return pm;
}

QPixmap PlatformIconProvider::loadIconForPath(const QString& platformId, const QString& iconPath, const QSize& targetSize) const {
    if (iconPath.isEmpty()) {
        return QPixmap();
    }
    const QFileInfo fi(iconPath);
    if (!fi.exists()) {
        return QPixmap();
    }

    const QString ext = fi.suffix().toLower();
    QPixmap rawPixmap;
    if (ext == QStringLiteral("png") || ext == QStringLiteral("svg") || ext == QStringLiteral("jpg")) {
        QImage img(iconPath);
        if (!img.isNull()) {
            rawPixmap = QPixmap::fromImage(img);
        }
    } else if (ext == QStringLiteral("ico")) {
        QIcon ico(iconPath);
        rawPixmap = ico.pixmap(QSize(qMax(targetSize.width(), 64), qMax(targetSize.height(), 64)));
    }
#ifdef Q_OS_WIN
    else if (ext == QStringLiteral("exe")) {
        using PrivateExtractIconsWFn = UINT(WINAPI*)(LPCWSTR, int, int, int, HICON*, UINT*, UINT, UINT);
        static auto extractFn = reinterpret_cast<PrivateExtractIconsWFn>(
            QLibrary::resolve(QStringLiteral("user32"), "PrivateExtractIconsW"));

        if (extractFn) {
            HICON hIcon = nullptr;
            UINT iconId = 0;
            const std::wstring wPath = iconPath.toStdWString();
            const UINT count = extractFn(
                wPath.c_str(),
                0,
                qMax(targetSize.width(), 64),
                qMax(targetSize.height(), 64),
                &hIcon,
                &iconId,
                1,
                LR_LOADFROMFILE
            );
            if (count > 0 && hIcon) {
                QImage img = QImage::fromHICON(hIcon);
                DestroyIcon(hIcon);
                if (!img.isNull()) {
                    rawPixmap = QPixmap::fromImage(img);
                }
            }
        }
        if (rawPixmap.isNull()) {
            QFileIconProvider provider;
            QIcon sysIcon = provider.icon(fi);
            rawPixmap = sysIcon.pixmap(QSize(qMax(targetSize.width(), 64), qMax(targetSize.height(), 64)));
        }
    }
#endif

    if (rawPixmap.isNull()) {
        return QPixmap();
    }

    // Check opaque pixel luminance, chroma, and coverage so only light monochrome transparent glyphs
    // (such as Codex's white-on-transparent icon) receive a medium frosted slate contrast plate.
    QImage argb = rawPixmap.toImage().convertToFormat(QImage::Format_ARGB32);
    double lumaSum = 0.0;
    double chromaSum = 0.0;
    int opaqueCount = 0;
    const int totalPixels = qMax(1, argb.width() * argb.height());
    for (int y = 0; y < argb.height(); ++y) {
        const QRgb* row = reinterpret_cast<const QRgb*>(argb.constScanLine(y));
        for (int x = 0; x < argb.width(); ++x) {
            const QRgb px = row[x];
            const int alpha = qAlpha(px);
            if (alpha > 40) {
                const int r = qRed(px);
                const int g = qGreen(px);
                const int b = qBlue(px);
                const double luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                const int chroma = qMax(r, qMax(g, b)) - qMin(r, qMin(g, b));
                lumaSum += luma;
                chromaSum += chroma;
                ++opaqueCount;
            }
        }
    }
    const double opaqueRatio = static_cast<double>(opaqueCount) / totalPixels;
    const double avgLuma = (opaqueCount > 0) ? (lumaSum / opaqueCount) : 0.0;
    const double avgChroma = (opaqueCount > 0) ? (chromaSum / opaqueCount) : 0.0;
    const bool needsContrastBackdrop =
        (avgLuma > 195.0 && avgChroma < 30.0 && opaqueRatio < 0.72) ||
        (platformId == QStringLiteral("codex") && avgLuma > 165.0 && opaqueRatio < 0.78);

    if (needsContrastBackdrop) {
        QPixmap framed(targetSize);
        framed.fill(Qt::transparent);

        QPainter painter(&framed);
        painter.setRenderHint(QPainter::Antialiasing, true);
        painter.setRenderHint(QPainter::SmoothPixmapTransform, true);

        QLinearGradient bgGrad(0, 0, targetSize.width(), targetSize.height());
        bgGrad.setColorAt(0.0, QColor(92, 108, 136, 132));
        bgGrad.setColorAt(0.55, QColor(68, 82, 108, 148));
        bgGrad.setColorAt(1.0, QColor(52, 66, 92, 166));

        QPainterPath pill;
        const qreal r = targetSize.width() * 0.26;
        pill.addRoundedRect(QRectF(0.5, 0.5, targetSize.width() - 1.0, targetSize.height() - 1.0), r, r);
        painter.fillPath(pill, bgGrad);

        // Subtle top-left glass specular sheen
        painter.save();
        painter.setClipPath(pill);
        QLinearGradient sheen(0, 0, 0, targetSize.height() * 0.55);
        sheen.setColorAt(0.0, QColor(255, 255, 255, 52));
        sheen.setColorAt(1.0, QColor(255, 255, 255, 0));
        painter.fillRect(QRectF(0, 0, targetSize.width(), targetSize.height() * 0.55), sheen);
        painter.restore();

        painter.setPen(QPen(QColor(255, 255, 255, 128), 1.0));
        painter.drawPath(pill);

        const int pad = qMax(2, targetSize.width() * 14 / 100);
        const QSize innerSize(qMax(8, targetSize.width() - pad * 2), qMax(8, targetSize.height() - pad * 2));
        const QPixmap scaled = rawPixmap.scaled(innerSize, Qt::KeepAspectRatio, Qt::SmoothTransformation);
        const int dx = (targetSize.width() - scaled.width()) / 2;
        const int dy = (targetSize.height() - scaled.height()) / 2;
        painter.drawPixmap(dx, dy, scaled);
        return framed;
    }

    return rawPixmap.scaled(targetSize, Qt::KeepAspectRatio, Qt::SmoothTransformation);
}

QPixmap PlatformIconProvider::paintFallbackBadge(const QString& platformId, const QSize& targetSize) const {
    QPixmap pm(targetSize);
    pm.fill(Qt::transparent);

    QPainter painter(&pm);
    painter.setRenderHint(QPainter::Antialiasing, true);

    const qreal w = targetSize.width();
    const qreal h = targetSize.height();
    const qreal s = qMin(w, h);

    QLinearGradient bg(0, 0, w, h);
    if (platformId == QStringLiteral("codex")) {
        bg.setColorAt(0.0, QColor(QStringLiteral("#0D9488")));
        bg.setColorAt(1.0, QColor(QStringLiteral("#10B981")));
    } else if (platformId == QStringLiteral("dsh")) {
        bg.setColorAt(0.0, QColor(QStringLiteral("#4F46E5")));
        bg.setColorAt(1.0, QColor(QStringLiteral("#0EA5E9")));
    } else {
        bg.setColorAt(0.0, QColor(QStringLiteral("#3B5BFF")));
        bg.setColorAt(1.0, QColor(QStringLiteral("#7C3AED")));
    }

    QPainterPath squircle;
    squircle.addRoundedRect(QRectF(0.5, 0.5, w - 1.0, h - 1.0), w * 0.25, h * 0.25);
    painter.fillPath(squircle, bg);

    // Subtle glass sheen
    painter.save();
    painter.setClipPath(squircle);
    QLinearGradient sheen(0, 0, 0, h * 0.52);
    sheen.setColorAt(0.0, QColor(255, 255, 255, 62));
    sheen.setColorAt(1.0, QColor(255, 255, 255, 0));
    painter.fillRect(QRectF(0, 0, w, h * 0.52), sheen);
    painter.restore();

    painter.setPen(QPen(QColor(255, 255, 255, 110), 1.0));
    painter.drawPath(squircle);

    // Crisp geometric vector emblem per platform (no generic letters)
    QPen pen(Qt::white, qMax(1.6, s * 0.085), Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin);
    painter.setPen(pen);
    painter.setBrush(Qt::NoBrush);

    if (platformId == QStringLiteral("codex")) {
        // Stylized hexagonal code-prism emblem
        QPainterPath hex;
        const qreal cx = w * 0.5, cy = h * 0.5, r = s * 0.28;
        for (int i = 0; i < 6; ++i) {
            const qreal ang = (-90.0 + i * 60.0) * 3.14159265 / 180.0;
            const QPointF pt(cx + r * qCos(ang), cy + r * qSin(ang));
            if (i == 0) hex.moveTo(pt);
            else hex.lineTo(pt);
        }
        hex.closeSubpath();
        painter.drawPath(hex);
        painter.setBrush(Qt::white);
        painter.setPen(Qt::NoPen);
        painter.drawEllipse(QPointF(cx, cy), s * 0.08, s * 0.08);
    } else if (platformId == QStringLiteral("dsh")) {
        // Stylized dual-arc horizon wave + spark
        QPainterPath wave;
        wave.moveTo(w * 0.24, h * 0.56);
        wave.cubicTo(w * 0.38, h * 0.30, w * 0.62, h * 0.74, w * 0.76, h * 0.44);
        painter.drawPath(wave);
        painter.setBrush(QColor(QStringLiteral("#BAE6FD")));
        painter.setPen(Qt::NoPen);
        painter.drawEllipse(QPointF(w * 0.50, h * 0.30), s * 0.075, s * 0.075);
    } else {
        // Antigravity: rising orbital A-chevron + floating apex dot
        QPainterPath chevron;
        chevron.moveTo(w * 0.28, h * 0.72);
        chevron.lineTo(w * 0.50, h * 0.27);
        chevron.lineTo(w * 0.72, h * 0.72);
        painter.drawPath(chevron);
        painter.setBrush(QColor(QStringLiteral("#BAE6FD")));
        painter.setPen(Qt::NoPen);
        painter.drawEllipse(QPointF(w * 0.50, h * 0.56), s * 0.075, s * 0.075);
    }

    return pm;
}

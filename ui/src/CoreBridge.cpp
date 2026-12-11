#include "CoreBridge.h"
#include "PlatformIconProvider.h"
#include "WinBackdrop.h"
#include "agent_manage_core.h"

#include <QClipboard>
#include <QColor>
#include <QDesktopServices>
#include <QDir>
#include <QFile>
#include <QFileDialog>
#include <QFileInfo>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMetaObject>
#include <QPointer>
#include <QProcess>
#include <QQuickWindow>
#include <QSaveFile>
#include <QUrl>

#include <thread>

CoreBridge::CoreBridge(PlatformIconProvider* iconProvider, QObject* parent)
    : QObject(parent), m_iconProvider(iconProvider) {
    refreshInitialState();
}

QString CoreBridge::currentTheme() const {
    return m_currentTheme;
}

void CoreBridge::setCurrentTheme(const QString& theme) {
    const QString normalized = (theme == QStringLiteral("dark")) ? QStringLiteral("dark") : QStringLiteral("light");
    if (m_currentTheme == normalized) {
        return;
    }
    m_currentTheme = normalized;
    QVariantMap payload;
    payload.insert(QStringLiteral("theme"), m_currentTheme);
    callCore(QStringLiteral("set_theme"), payload);
    emit currentThemeChanged();
}

QString CoreBridge::accentPreset() const {
    return m_accentPreset;
}

void CoreBridge::setAccentPreset(const QString& preset) {
    if (preset.isEmpty() || m_accentPreset == preset) {
        return;
    }
    m_accentPreset = preset;
    saveUiPrefs();
    emit uiPrefsChanged();
}

QString CoreBridge::backgroundTheme() const {
    return m_backgroundTheme;
}

void CoreBridge::setBackgroundTheme(const QString& bg) {
    if (bg.isEmpty() || m_backgroundTheme == bg) {
        return;
    }
    m_backgroundTheme = bg;
    saveUiPrefs();
    emit uiPrefsChanged();
}

bool CoreBridge::framelessWindow() const {
    return m_framelessWindow;
}

void CoreBridge::setFramelessWindow(bool enabled) {
    if (m_framelessWindow == enabled) {
        return;
    }
    m_framelessWindow = enabled;
    saveUiPrefs();
    emit uiPrefsChanged();
}

bool CoreBridge::roundedWindow() const {
    return m_roundedWindow;
}

void CoreBridge::setRoundedWindow(bool enabled) {
    if (m_roundedWindow == enabled) {
        return;
    }
    m_roundedWindow = enabled;
    saveUiPrefs();
    emit uiPrefsChanged();
}

bool CoreBridge::liquidGlass() const {
    return m_liquidGlass;
}

void CoreBridge::setLiquidGlass(bool enabled) {
    if (m_liquidGlass == enabled) {
        return;
    }
    m_liquidGlass = enabled;
    saveUiPrefs();
    emit uiPrefsChanged();
}

void CoreBridge::loadUiPrefs() {
    if (m_dataDir.isEmpty()) {
        return;
    }
    const QString prefsPath = QDir(m_dataDir).filePath(QStringLiteral("ui_prefs.json"));
    QFile file(prefsPath);
    if (!file.exists() || !file.open(QIODevice::ReadOnly)) {
        return;
    }
    const QJsonDocument doc = QJsonDocument::fromJson(file.readAll());
    if (!doc.isObject()) {
        return;
    }
    const QJsonObject obj = doc.object();
    const QString accent = obj.value(QStringLiteral("accent_preset")).toString();
    if (!accent.isEmpty()) {
        m_accentPreset = accent;
    }
    const QString bg = obj.value(QStringLiteral("background_theme")).toString();
    if (!bg.isEmpty()) {
        m_backgroundTheme = bg;
    }
    if (obj.contains(QStringLiteral("frameless_window"))) {
        m_framelessWindow = obj.value(QStringLiteral("frameless_window")).toBool(false);
    }
    if (obj.contains(QStringLiteral("rounded_window"))) {
        m_roundedWindow = obj.value(QStringLiteral("rounded_window")).toBool(true);
    }
    if (obj.contains(QStringLiteral("liquid_glass"))) {
        m_liquidGlass = obj.value(QStringLiteral("liquid_glass")).toBool(false);
    }
    emit uiPrefsChanged();
}

void CoreBridge::saveUiPrefs() const {
    if (m_dataDir.isEmpty()) {
        return;
    }
    QDir().mkpath(m_dataDir);
    const QString prefsPath = QDir(m_dataDir).filePath(QStringLiteral("ui_prefs.json"));
    QJsonObject obj;
    obj.insert(QStringLiteral("accent_preset"), m_accentPreset);
    obj.insert(QStringLiteral("background_theme"), m_backgroundTheme);
    obj.insert(QStringLiteral("frameless_window"), m_framelessWindow);
    obj.insert(QStringLiteral("rounded_window"), m_roundedWindow);
    obj.insert(QStringLiteral("liquid_glass"), m_liquidGlass);

    QSaveFile file(prefsPath);
    if (file.open(QIODevice::WriteOnly)) {
        file.write(QJsonDocument(obj).toJson(QJsonDocument::Indented));
        file.commit();
    }
}

QString CoreBridge::activePlatform() const {
    return m_activePlatform;
}

void CoreBridge::setActivePlatform(const QString& platform) {
    if (m_activePlatform == platform || platform.isEmpty()) {
        return;
    }
    m_activePlatform = platform;
    emit activePlatformChanged();
}

QString CoreBridge::coreVersion() const {
    const char* ver = am_version();
    return ver ? QString::fromUtf8(ver) : QStringLiteral("0.1.0");
}

QString CoreBridge::dataDir() const {
    return m_dataDir;
}

int CoreBridge::iconRevision() const {
    return m_iconRevision;
}

void CoreBridge::refreshInitialState() {
    const QVariantMap res = callCore(QStringLiteral("get_app_state"));
    if (res.value(QStringLiteral("ok")).toBool()) {
        const QVariantMap data = res.value(QStringLiteral("data")).toMap();
        const QString theme = data.value(QStringLiteral("theme"), QStringLiteral("light")).toString();
        if (m_currentTheme != theme) {
            m_currentTheme = (theme == QStringLiteral("dark")) ? QStringLiteral("dark") : QStringLiteral("light");
            emit currentThemeChanged();
        }
        m_dataDir = data.value(QStringLiteral("data_dir")).toString();
        loadUiPrefs();
        registerIconsFromPlatformList(data.value(QStringLiteral("platforms")).toList());
        emit stateRefreshed();
    }
}

QVariantMap CoreBridge::dispatchRaw(const QString& action, const QVariantMap& payload) {
    QJsonObject req;
    req.insert(QStringLiteral("action"), action);
    req.insert(QStringLiteral("payload"), QJsonObject::fromVariantMap(payload));

    const QByteArray utf8Req = QJsonDocument(req).toJson(QJsonDocument::Compact);
    char* rawResp = am_dispatch(utf8Req.constData());
    if (!rawResp) {
        QVariantMap err;
        err.insert(QStringLiteral("code"), QStringLiteral("NULL_RESPONSE"));
        err.insert(QStringLiteral("message"), QStringLiteral("内核返回空指针"));
        QVariantMap wrap;
        wrap.insert(QStringLiteral("ok"), false);
        wrap.insert(QStringLiteral("error"), err);
        return wrap;
    }

    const QByteArray respBytes(rawResp);
    am_free_string(rawResp);

    const QJsonDocument doc = QJsonDocument::fromJson(respBytes);
    if (!doc.isObject()) {
        QVariantMap err;
        err.insert(QStringLiteral("code"), QStringLiteral("JSON_DECODE_ERROR"));
        err.insert(QStringLiteral("message"), QStringLiteral("无法解析内核返回的 JSON 数据"));
        QVariantMap wrap;
        wrap.insert(QStringLiteral("ok"), false);
        wrap.insert(QStringLiteral("error"), err);
        return wrap;
    }

    return doc.object().toVariantMap();
}

void CoreBridge::registerIconsFromPlatformList(const QVariantList& platforms) {
    if (!m_iconProvider) {
        return;
    }
    bool changed = false;
    for (const QVariant& item : platforms) {
        const QVariantMap map = item.toMap();
        const QString id = map.value(QStringLiteral("id")).toString();
        const QString iconPath = map.value(QStringLiteral("icon_path")).toString();
        if (!id.isEmpty() && !iconPath.isEmpty()) {
            m_iconProvider->registerPlatformIcon(id, iconPath);
            changed = true;
        }
    }
    if (changed) {
        ++m_iconRevision;
        emit iconRevisionChanged();
    }
}

QVariantMap CoreBridge::callCore(const QString& action, const QVariantMap& payload) {
    const QVariantMap res = dispatchRaw(action, payload);
    if (res.value(QStringLiteral("ok")).toBool() && action == QStringLiteral("discover_platforms")) {
        registerIconsFromPlatformList(res.value(QStringLiteral("data")).toList());
    }
    return res;
}

void CoreBridge::callCoreAsync(const QString& requestId, const QString& action, const QVariantMap& payload) {
    std::thread([this, requestId, action, payload]() {
        const QVariantMap res = dispatchRaw(action, payload);
        QMetaObject::invokeMethod(
            this,
            [this, requestId, action, res]() {
                if (res.value(QStringLiteral("ok")).toBool() && action == QStringLiteral("discover_platforms")) {
                    registerIconsFromPlatformList(res.value(QStringLiteral("data")).toList());
                }
                emit asyncResultReady(requestId, res);
            },
            Qt::QueuedConnection
        );
    }).detach();
}

QString CoreBridge::pickFile(const QString& title, const QString& filter, const QString& initialDir) {
    QString startDir = initialDir;
    if (!startDir.isEmpty()) {
        QFileInfo fi(startDir);
        if (fi.isFile()) {
            startDir = fi.absolutePath();
        }
    }
    return QFileDialog::getOpenFileName(nullptr, title, startDir, filter);
}

QString CoreBridge::pickFolder(const QString& title, const QString& initialDir) {
    return QFileDialog::getExistingDirectory(nullptr, title, initialDir,
        QFileDialog::ShowDirsOnly | QFileDialog::DontResolveSymlinks);
}

QString CoreBridge::saveFile(const QString& title, const QString& filter, const QString& suggestedPath) {
    return QFileDialog::getSaveFileName(nullptr, title, suggestedPath, filter);
}

bool CoreBridge::openInExplorer(const QString& path) {
    if (path.isEmpty()) {
        return false;
    }
    const QFileInfo fi(path);
#ifdef Q_OS_WIN
    if (fi.exists()) {
        const QString native = QDir::toNativeSeparators(fi.absoluteFilePath());
        if (fi.isFile()) {
            return QProcess::startDetached(QStringLiteral("explorer.exe"), { QStringLiteral("/select,") + native });
        }
        return QDesktopServices::openUrl(QUrl::fromLocalFile(fi.absoluteFilePath()));
    }
#endif
    if (fi.dir().exists()) {
        return QDesktopServices::openUrl(QUrl::fromLocalFile(fi.dir().absolutePath()));
    }
    return false;
}

void CoreBridge::copyToClipboard(const QString& text) {
    if (auto* cb = QGuiApplication::clipboard()) {
        cb->setText(text);
    }
}

void CoreBridge::applyWindowBackdrop(QWindow* window, bool darkMode) {
    WinBackdrop::applyToWindow(window, darkMode, m_framelessWindow, m_roundedWindow);
}

void CoreBridge::applyWindowStyle(QWindow* window, bool frameless, bool darkMode, bool rounded) {
    if (!window) {
        return;
    }
    auto* quickWin = qobject_cast<QQuickWindow*>(window);
    if (quickWin) {
        quickWin->setColor(QColor(Qt::transparent));
    }

    const bool currentlyFrameless = window->flags().testFlag(Qt::FramelessWindowHint);
    const bool alreadyCreated = window->handle() != nullptr;

    // Always keep the latest requested style so coalesced toggles apply exact final state
    m_pendingFrameless = frameless;
    m_pendingDarkMode = darkMode;
    m_pendingRounded = rounded;

    if (currentlyFrameless != frameless) {
        if (!alreadyCreated) {
            const Qt::WindowFlags nextFlags = frameless
                ? (Qt::Window | Qt::FramelessWindowHint | Qt::WindowMinimizeButtonHint | Qt::WindowMaximizeButtonHint | Qt::WindowSystemMenuHint)
                : Qt::Window;
            window->setFlags(nextFlags);
            WinBackdrop::applyToWindow(window, darkMode, frameless, rounded);
            return;
        }

        // Coalesce rapid back-to-back calls (e.g. "一键全开" mutating framelessWindow + liquidGlass in one tick)
        // so native HWND & D3D11 RHI SceneGraph are recreated at most once cleanly.
        if (m_windowRecreatePending) {
            return;
        }
        m_windowRecreatePending = true;

        QPointer<QWindow> winPtr(window);
        QMetaObject::invokeMethod(
            this,
            [this, winPtr]() {
                m_windowRecreatePending = false;
                if (!winPtr) {
                    return;
                }
                const bool targetFrameless = m_pendingFrameless;
                const bool targetDark = m_pendingDarkMode;
                const bool targetRounded = m_pendingRounded;

                if (winPtr->flags().testFlag(Qt::FramelessWindowHint) == targetFrameless) {
                    WinBackdrop::applyToWindow(winPtr.data(), targetDark, targetFrameless, targetRounded);
                    return;
                }

                const Qt::WindowFlags nextFlags = targetFrameless
                    ? (Qt::Window | Qt::FramelessWindowHint | Qt::WindowMinimizeButtonHint | Qt::WindowMaximizeButtonHint | Qt::WindowSystemMenuHint)
                    : Qt::Window;

                const QRect savedGeom = winPtr->geometry();
                const Qt::WindowStates savedStates = winPtr->windowStates();
                const bool wasVisible = winPtr->isVisible();

                winPtr->hide();
                winPtr->destroy();
                winPtr->setFlags(nextFlags);
                if (auto* qw = qobject_cast<QQuickWindow*>(winPtr.data())) {
                    qw->setColor(QColor(Qt::transparent));
                }
                winPtr->create();
                if (!savedStates.testFlag(Qt::WindowMaximized) && !savedStates.testFlag(Qt::WindowFullScreen) && savedGeom.isValid()) {
                    winPtr->setGeometry(savedGeom);
                }
                WinBackdrop::applyToWindow(winPtr.data(), targetDark, targetFrameless, targetRounded);
                if (wasVisible) {
                    if (savedStates.testFlag(Qt::WindowFullScreen)) {
                        winPtr->showFullScreen();
                    } else if (savedStates.testFlag(Qt::WindowMaximized)) {
                        winPtr->showMaximized();
                    } else {
                        winPtr->show();
                    }
                    winPtr->raise();
                    winPtr->requestActivate();
                    winPtr->requestUpdate();
                }
                emit windowRecreated();
            },
            Qt::QueuedConnection
        );
        return;
    }

    if (!m_windowRecreatePending) {
        WinBackdrop::applyToWindow(window, darkMode, frameless, rounded);
    }
}

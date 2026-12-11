#pragma once

#include <QObject>
#include <QString>
#include <QVariantMap>
#include <QWindow>

class PlatformIconProvider;

class CoreBridge : public QObject {
    Q_OBJECT
    Q_PROPERTY(QString currentTheme READ currentTheme WRITE setCurrentTheme NOTIFY currentThemeChanged)
    Q_PROPERTY(QString accentPreset READ accentPreset WRITE setAccentPreset NOTIFY uiPrefsChanged)
    Q_PROPERTY(QString backgroundTheme READ backgroundTheme WRITE setBackgroundTheme NOTIFY uiPrefsChanged)
    Q_PROPERTY(bool framelessWindow READ framelessWindow WRITE setFramelessWindow NOTIFY uiPrefsChanged)
    Q_PROPERTY(bool roundedWindow READ roundedWindow WRITE setRoundedWindow NOTIFY uiPrefsChanged)
    Q_PROPERTY(bool liquidGlass READ liquidGlass WRITE setLiquidGlass NOTIFY uiPrefsChanged)
    Q_PROPERTY(QString activePlatform READ activePlatform WRITE setActivePlatform NOTIFY activePlatformChanged)
    Q_PROPERTY(QString coreVersion READ coreVersion CONSTANT)
    Q_PROPERTY(QString dataDir READ dataDir NOTIFY stateRefreshed)
    Q_PROPERTY(int iconRevision READ iconRevision NOTIFY iconRevisionChanged)

public:
    explicit CoreBridge(PlatformIconProvider* iconProvider = nullptr, QObject* parent = nullptr);

    QString currentTheme() const;
    void setCurrentTheme(const QString& theme);

    QString accentPreset() const;
    void setAccentPreset(const QString& preset);

    QString backgroundTheme() const;
    void setBackgroundTheme(const QString& bg);

    bool framelessWindow() const;
    void setFramelessWindow(bool enabled);

    bool roundedWindow() const;
    void setRoundedWindow(bool enabled);

    bool liquidGlass() const;
    void setLiquidGlass(bool enabled);

    QString activePlatform() const;
    void setActivePlatform(const QString& platform);

    QString coreVersion() const;
    QString dataDir() const;
    int iconRevision() const;

    Q_INVOKABLE QVariantMap callCore(const QString& action, const QVariantMap& payload = QVariantMap());
    Q_INVOKABLE void callCoreAsync(const QString& requestId, const QString& action, const QVariantMap& payload = QVariantMap());
    Q_INVOKABLE QString pickFile(const QString& title, const QString& filter, const QString& initialDir = QString());
    Q_INVOKABLE QString pickFolder(const QString& title, const QString& initialDir = QString());
    Q_INVOKABLE QString saveFile(const QString& title, const QString& filter, const QString& suggestedPath = QString());
    Q_INVOKABLE bool openInExplorer(const QString& path);
    Q_INVOKABLE void copyToClipboard(const QString& text);
    Q_INVOKABLE void applyWindowBackdrop(QWindow* window, bool darkMode);
    Q_INVOKABLE void applyWindowStyle(QWindow* window, bool frameless, bool darkMode, bool rounded);
    Q_INVOKABLE void refreshInitialState();

signals:
    void currentThemeChanged();
    void uiPrefsChanged();
    void activePlatformChanged();
    void stateRefreshed();
    void iconRevisionChanged();
    void windowRecreated();
    void asyncResultReady(const QString& requestId, const QVariantMap& result);

private:
    static QVariantMap dispatchRaw(const QString& action, const QVariantMap& payload);
    void registerIconsFromPlatformList(const QVariantList& platforms);
    void loadUiPrefs();
    void saveUiPrefs() const;

    PlatformIconProvider* m_iconProvider = nullptr;
    QString m_currentTheme = QStringLiteral("light");
    QString m_accentPreset = QStringLiteral("cobalt");
    QString m_backgroundTheme = QStringLiteral("aurora");
    bool m_framelessWindow = false;
    bool m_roundedWindow = true;
    bool m_liquidGlass = false;
    QString m_activePlatform = QStringLiteral("antigravity");
    QString m_dataDir;
    int m_iconRevision = 1;
    bool m_windowRecreatePending = false;
    bool m_pendingFrameless = false;
    bool m_pendingDarkMode = false;
    bool m_pendingRounded = true;
};

#include "CoreBridge.h"
#include "PlatformIconProvider.h"
#include "agent_manage_core.h"

#include <QAction>
#include <QApplication>
#include <QByteArray>
#include <QFont>
#include <QIcon>
#include <QLinearGradient>
#include <QMenu>
#include <QPainter>
#include <QPixmap>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QSurfaceFormat>
#include <QSystemTrayIcon>
#include <cstdio>

static QtMessageHandler g_prevQtMsgHandler = nullptr;

static void agentManageQtMessageHandler(QtMsgType type, const QMessageLogContext& ctx, const QString& msg) {
    if (type == QtWarningMsg || type == QtCriticalMsg || type == QtFatalMsg) {
        const char* level = (type == QtWarningMsg) ? "WARN" : "ERROR";
        QString full = msg;
        if (ctx.file && ctx.line > 0) {
            full += QStringLiteral(" (%1:%2)").arg(QString::fromUtf8(ctx.file)).arg(ctx.line);
        }
        const QByteArray utf8 = full.toUtf8();
        am_log_debug(level, "QT_QML", utf8.constData());
    }
    if (g_prevQtMsgHandler) {
        g_prevQtMsgHandler(type, ctx, msg);
    }
}

static QIcon buildAppTrayIcon() {
    QIcon icon;
    const QPixmap pm64(QStringLiteral(":/assets/app_icon_64.png"));
    const QPixmap pm256(QStringLiteral(":/assets/app_icon_256.png"));
    if (!pm64.isNull()) {
        icon.addPixmap(pm64);
    }
    if (!pm256.isNull()) {
        icon.addPixmap(pm256);
    }
    if (!icon.isNull()) {
        return icon;
    }

    QPixmap pm(64, 64);
    pm.fill(Qt::transparent);
    QPainter p(&pm);
    p.setRenderHint(QPainter::Antialiasing, true);
    QLinearGradient grad(0, 0, 64, 64);
    grad.setColorAt(0.0, QColor(29, 58, 138));
    grad.setColorAt(0.55, QColor(91, 61, 240));
    grad.setColorAt(1.0, QColor(14, 165, 233));
    p.setBrush(grad);
    p.setPen(Qt::NoPen);
    p.drawRoundedRect(3, 3, 58, 58, 15, 15);

    QFont f(QStringLiteral("Segoe UI"));
    f.setBold(true);
    f.setPixelSize(34);
    p.setFont(f);
    p.setPen(Qt::white);
    p.drawText(pm.rect(), Qt::AlignCenter, QStringLiteral("A"));
    p.end();
    return QIcon(pm);
}

class TrayController : public QObject {
    Q_OBJECT
public:
    explicit TrayController(QSystemTrayIcon* tray, QObject* parent = nullptr)
        : QObject(parent), m_tray(tray) {}

    Q_INVOKABLE bool trayAvailable() const {
        return m_tray && m_tray->isVisible() && !m_reallyQuitting;
    }

    Q_INVOKABLE void notifyMinimizedOnce() {
        if (m_tray && m_tray->isVisible() && !m_notifiedOnce) {
            m_notifiedOnce = true;
            m_tray->showMessage(
                QStringLiteral("SynapseDock 已最小化到系统托盘"),
                QStringLiteral("本地 RAG 引擎继续常驻保持热响应；点击托盘图标可恢复窗口，右键可彻底退出。"),
                QSystemTrayIcon::Information,
                3200
            );
        }
    }

    Q_INVOKABLE void quitApplication() {
        m_reallyQuitting = true;
        if (m_tray) {
            m_tray->hide();
        }
        QCoreApplication::quit();
    }

    void markQuitting() { m_reallyQuitting = true; }

private:
    QSystemTrayIcon* m_tray = nullptr;
    bool m_notifiedOnce = false;
    bool m_reallyQuitting = false;
};

int main(int argc, char* argv[]) {
    g_prevQtMsgHandler = qInstallMessageHandler(agentManageQtMessageHandler);

    QSurfaceFormat fmt = QSurfaceFormat::defaultFormat();
    fmt.setAlphaBufferSize(8);
    QSurfaceFormat::setDefaultFormat(fmt);

    QApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("SynapseDock"));
    app.setOrganizationName(QStringLiteral("SynapseDock"));

    const QIcon appIcon = buildAppTrayIcon();
    app.setWindowIcon(appIcon);

    QQuickStyle::setStyle(QStringLiteral("Basic"));

    QFont uiFont(QStringLiteral("Microsoft YaHei UI"));
    uiFont.setPointSize(10);
    app.setFont(uiFont);

    QSystemTrayIcon* tray = nullptr;
    QMenu* trayMenu = nullptr;
    if (QSystemTrayIcon::isSystemTrayAvailable()) {
        app.setQuitOnLastWindowClosed(false);
        tray = new QSystemTrayIcon(appIcon, &app);
        tray->setToolTip(QStringLiteral("SynapseDock · 多智能体与本地 RAG 记忆中枢"));
        trayMenu = new QMenu();
        tray->setContextMenu(trayMenu);
        tray->show();
    }

    TrayController trayCtrl(tray);
    auto* iconProvider = new PlatformIconProvider();
    CoreBridge bridge(iconProvider);

    QQmlApplicationEngine engine;
    engine.addImageProvider(QStringLiteral("platformicon"), iconProvider);
    engine.rootContext()->setContextProperty(QStringLiteral("Core"), &bridge);
    engine.rootContext()->setContextProperty(QStringLiteral("Tray"), &trayCtrl);

    QObject::connect(
        &engine,
        &QQmlApplicationEngine::objectCreationFailed,
        &app,
        []() { QCoreApplication::exit(-1); },
        Qt::QueuedConnection
    );

    engine.loadFromModule("AgentManage", "Main");

    auto restoreMainWindow = [&engine]() {
        const auto roots = engine.rootObjects();
        for (QObject* obj : roots) {
            if (auto* win = qobject_cast<QQuickWindow*>(obj)) {
                win->show();
                if (win->windowState() & Qt::WindowMinimized) {
                    win->showNormal();
                }
                win->raise();
                win->requestActivate();
                break;
            }
        }
    };

    if (tray && trayMenu) {
        QAction* showAct = trayMenu->addAction(QStringLiteral("显示主窗口"));
        trayMenu->addSeparator();
        QAction* quitAct = trayMenu->addAction(QStringLiteral("彻底退出（停止本地 RAG 引擎）"));
        QObject::connect(showAct, &QAction::triggered, &app, restoreMainWindow);
        QObject::connect(quitAct, &QAction::triggered, &app, [&trayCtrl]() {
            trayCtrl.quitApplication();
        });
        QObject::connect(tray, &QSystemTrayIcon::activated, &app,
            [&restoreMainWindow](QSystemTrayIcon::ActivationReason reason) {
                if (reason == QSystemTrayIcon::Trigger || reason == QSystemTrayIcon::DoubleClick) {
                    restoreMainWindow();
                }
            });
    }

    const int rc = app.exec();
    trayCtrl.markQuitting();
    if (tray) {
        tray->hide();
    }
    delete trayMenu;
    am_shutdown();
    return rc;
}

#include "main.moc"

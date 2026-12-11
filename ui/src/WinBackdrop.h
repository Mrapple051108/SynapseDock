#pragma once

#include <QWindow>

namespace WinBackdrop {

/**
 * Applies Windows 11 rounded corners, immersive light/dark frame, and
 * Mica/Acrylic backdrop when supported by the OS. Safe no-op on older builds.
 * In frameless mode, disables DWM backdrop/corner overrides so QML per-pixel
 * alpha rounded corners and outer shadows render cleanly without square artifacts.
 */
void applyToWindow(QWindow* window, bool darkMode, bool frameless = false, bool rounded = true);

} // namespace WinBackdrop

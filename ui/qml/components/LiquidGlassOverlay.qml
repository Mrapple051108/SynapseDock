import QtQuick
import AgentManage

/**
 * Apple-inspired Liquid Glass optical overlay:
 * Renders convex top-left dome specular sheen, chromatic cyan/accent prism dispersion
 * inside the curved bezel wall, subtle lower depth shadow, and the signature
 * dual-arc directional Fresnel specular rim highlight.
 */
Canvas {
    id: root
    anchors.fill: parent
    property real cornerRadius: Theme.radiusCard
    property bool active: Theme.liquidGlass
    property bool hovered: false
    property bool pressed: false
    property bool tinted: false
    property real intensity: 1.0

    opacity: active ? intensity : 0.0
    visible: opacity > 0.01
    antialiasing: true

    Behavior on opacity { NumberAnimation { duration: 280; easing.type: Easing.OutCubic } }

    property bool darkMode: Theme.isDark
    property color accentColor: Theme.accent

    onWidthChanged: if (visible) requestPaint()
    onHeightChanged: if (visible) requestPaint()
    onCornerRadiusChanged: if (visible) requestPaint()
    onDarkModeChanged: if (visible) requestPaint()
    onAccentColorChanged: if (visible) requestPaint()
    onHoveredChanged: if (visible) requestPaint()
    onPressedChanged: if (visible) requestPaint()
    onTintedChanged: if (visible) requestPaint()
    onVisibleChanged: if (visible) requestPaint()

    Connections {
        target: Theme
        function onSceneRevisionChanged() {
            if (root.visible) root.requestPaint()
        }
    }

    function roundedRectPath(ctx, x, y, w, h, r) {
        var rr = Math.max(0, Math.min(r, Math.min(w, h) / 2.0))
        ctx.beginPath()
        ctx.moveTo(x + rr, y)
        ctx.lineTo(x + w - rr, y)
        ctx.arcTo(x + w, y, x + w, y + rr, rr)
        ctx.lineTo(x + w, y + h - rr)
        ctx.arcTo(x + w, y + h, x + w - rr, y + h, rr)
        ctx.lineTo(x + rr, y + h)
        ctx.arcTo(x, y + h, x, y + h - rr, rr)
        ctx.lineTo(x, y + rr)
        ctx.arcTo(x, y, x + rr, y, rr)
        ctx.closePath()
    }

    function rgbaStr(c, a) {
        return "rgba(" + Math.round(c.r * 255) + "," + Math.round(c.g * 255) + "," + Math.round(c.b * 255) + "," + a.toFixed(3) + ")"
    }

    onPaint: {
        var ctx = getContext("2d")
        ctx.reset()
        var w = width, h = height
        if (w <= 2 || h <= 2) return

        var r = Math.min(cornerRadius, Math.min(w, h) / 2.0)
        var boost = pressed ? 1.28 : (hovered ? 1.18 : 1.0)

        // Clip interior optical lighting to the rounded shape
        ctx.save()
        roundedRectPath(ctx, 0.5, 0.5, w - 1.0, h - 1.0, Math.max(0, r - 0.5))
        ctx.clip()

        // 1. Curved convex top glass dome specular pool (ultra-smooth feathering with zero cutoff band)
        var sheenH = Math.max(16, Math.min(h * 0.45, 160))
        var tallAtten = h > 260 ? 0.55 : 1.0
        var topSheen = ctx.createLinearGradient(0, 0, 0, sheenH)
        var topAlpha = (darkMode ? 0.16 : 0.48) * boost * tallAtten
        if (tinted) topAlpha *= 1.15
        topSheen.addColorStop(0.0, "rgba(255,255,255," + Math.min(0.78, topAlpha).toFixed(3) + ")")
        topSheen.addColorStop(0.28, "rgba(255,255,255," + Math.min(0.36, topAlpha * 0.42).toFixed(3) + ")")
        topSheen.addColorStop(0.65, "rgba(255,255,255," + Math.min(0.12, topAlpha * 0.10).toFixed(3) + ")")
        topSheen.addColorStop(1.0, "rgba(255,255,255,0.0)")
        ctx.fillStyle = topSheen
        ctx.fillRect(0, 0, w, sheenH)

        // 2. Subtle bottom-right caustic chromatic bounce glow
        var bounceR = Math.max(w, h) * 0.68
        var bounce = ctx.createRadialGradient(w * 0.90, h * 0.96, 0, w * 0.90, h * 0.96, bounceR)
        var bounceA = (darkMode ? 0.16 : 0.13) * boost
        bounce.addColorStop(0.0, rgbaStr(accentColor, Math.min(0.40, bounceA)))
        bounce.addColorStop(0.45, "rgba(255,255,255," + (darkMode ? 0.05 : 0.14) + ")")
        bounce.addColorStop(1.0, "rgba(255,255,255,0.0)")
        ctx.fillStyle = bounce
        ctx.fillRect(0, 0, w, h)

        // 3. Chromatic prism dispersion bezel band (cyan-blue left-top <-> accent/violet right-bottom)
        roundedRectPath(ctx, 2.2, 2.2, w - 4.4, h - 4.4, Math.max(0, r - 2.2))
        var prismGrad = ctx.createLinearGradient(0, 0, w, h)
        var pAlpha = (darkMode ? 0.24 : 0.22) * boost
        prismGrad.addColorStop(0.0, "rgba(56,189,248," + Math.min(0.46, pAlpha).toFixed(3) + ")")
        prismGrad.addColorStop(0.32, "rgba(255,255,255," + (darkMode ? 0.14 : 0.42) + ")")
        prismGrad.addColorStop(0.68, rgbaStr(accentColor, Math.min(0.38, pAlpha * 0.95)))
        prismGrad.addColorStop(1.0, "rgba(167,139,250," + Math.min(0.40, pAlpha * 0.85).toFixed(3) + ")")
        ctx.strokeStyle = prismGrad
        ctx.lineWidth = 1.6
        ctx.stroke()

        // 4. Faint lower-rim refraction shadow for sculpted physical glass depth
        var botGrad = ctx.createLinearGradient(0, h - 6, 0, h)
        botGrad.addColorStop(0.0, "rgba(0,0,0,0.0)")
        botGrad.addColorStop(1.0, darkMode ? "rgba(0,0,0,0.22)" : "rgba(15,23,42,0.07)")
        ctx.fillStyle = botGrad
        ctx.fillRect(0, h - 6, w, 6)

        ctx.restore()

        // 5. Signature Apple Liquid Glass Dual-Arc Directional Fresnel Specular Rim
        roundedRectPath(ctx, 0.75, 0.75, w - 1.5, h - 1.5, Math.max(0, r - 0.75))
        var rimGrad = ctx.createLinearGradient(0, 0, w, h)
        var peak1 = Math.min(0.99, (darkMode ? 0.76 : 0.98) * boost)
        var midSoft = darkMode ? 0.10 : 0.22
        var peak2 = Math.min(0.92, (darkMode ? 0.54 : 0.80) * boost)
        rimGrad.addColorStop(0.0, "rgba(255,255,255," + peak1.toFixed(3) + ")")
        rimGrad.addColorStop(0.22, "rgba(255,255,255," + (peak1 * 0.48).toFixed(3) + ")")
        rimGrad.addColorStop(0.48, "rgba(255,255,255," + midSoft.toFixed(3) + ")")
        rimGrad.addColorStop(0.75, rgbaStr(accentColor, darkMode ? 0.28 : 0.24))
        rimGrad.addColorStop(1.0, "rgba(255,255,255," + peak2.toFixed(3) + ")")
        ctx.strokeStyle = rimGrad
        ctx.lineWidth = 1.45
        ctx.stroke()
    }
}

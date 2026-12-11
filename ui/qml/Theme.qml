pragma Singleton
import QtQuick

QtObject {
    id: theme

    // Core personalization state (synced with CoreBridge)
    property bool isDark: false
    property string accentPreset: "cobalt"       // cobalt | violet | rose | amber | emerald | cyan | slate
    property string backgroundTheme: "aurora"    // aurora | silk | prism | starfield | minimal
    property bool framelessWindow: false
    property bool roundedWindow: true
    property bool liquidGlass: false

    // Shared backdrop item for real live optical refraction in Liquid Glass mode
    property Item backdropSourceItem: null
    property Item backdropRootItem: null
    property int sceneRevision: 1

    readonly property var accentPresets: [
        {
            id: "cobalt", name: "曜石蓝",
            light: "#4F6EF7", lightHover: "#3D5CE6", lightSec: "#0EA5E9",
            dark: "#6B8AFF", darkHover: "#859EFF", darkSec: "#38BDF8",
            swatch: "#4F6EF7"
        },
        {
            id: "violet", name: "极光紫",
            light: "#7C3AED", lightHover: "#6D28D9", lightSec: "#EC4899",
            dark: "#A78BFA", darkHover: "#C4B5FD", darkSec: "#F472B6",
            swatch: "#7C3AED"
        },
        {
            id: "cyan", name: "冰川青",
            light: "#0284C7", lightHover: "#0369A1", lightSec: "#14B8A6",
            dark: "#38BDF8", darkHover: "#7DD3FC", darkSec: "#2DD4BF",
            swatch: "#0EA5E9"
        },
        {
            id: "emerald", name: "翡翠绿",
            light: "#059669", lightHover: "#047857", lightSec: "#0EA5E9",
            dark: "#34D399", darkHover: "#6EE7B7", darkSec: "#38BDF8",
            swatch: "#10B981"
        },
        {
            id: "rose", name: "绯樱粉",
            light: "#E11D48", lightHover: "#BE123C", lightSec: "#F97316",
            dark: "#FB7185", darkHover: "#FDA4AF", darkSec: "#FB923C",
            swatch: "#F43F5E"
        },
        {
            id: "amber", name: "琥珀橙",
            light: "#EA580C", lightHover: "#C2410C", lightSec: "#F59E0B",
            dark: "#FB923C", darkHover: "#FDBA74", darkSec: "#FBBF24",
            swatch: "#F97316"
        },
        {
            id: "slate", name: "钛金灰",
            light: "#475569", lightHover: "#334155", lightSec: "#64748B",
            dark: "#94A3B8", darkHover: "#CBD5E1", darkSec: "#64748B",
            swatch: "#64748B"
        }
    ]

    readonly property var backgroundThemes: [
        { id: "aurora", name: "流光几何", desc: "柔和悬浮光晕与视差动效" },
        { id: "silk", name: "液态丝绸", desc: "多层流动渐变织纹，极配液态玻璃" },
        { id: "prism", name: "棱镜折射", desc: "斜向晶体光束与焦散质感" },
        { id: "starfield", name: "星穹微光", desc: "轨道光环与细腻微光浮尘" },
        { id: "minimal", name: "极简雾面", desc: "纯净建筑级渐变与微距网格" }
    ]

    function currentAccentMeta() {
        for (var i = 0; i < accentPresets.length; i++) {
            if (accentPresets[i].id === accentPreset) return accentPresets[i]
        }
        return accentPresets[0]
    }

    function currentBackgroundName() {
        for (var i = 0; i < backgroundThemes.length; i++) {
            if (backgroundThemes[i].id === backgroundTheme) return backgroundThemes[i].name
        }
        return "流光几何"
    }

    // Flat & modern geometric tokens
    readonly property int radiusCard: liquidGlass ? 18 : 14
    readonly property int radiusControl: liquidGlass ? 11 : 9
    readonly property int radiusPill: 999
    readonly property int spacingSm: 8
    readonly property int spacingMd: 12
    readonly property int spacingLg: 18

    // Animated Accent Palette (smoothly glides across the entire app on preset/mode switch!)
    property color accent: isDark ? currentAccentMeta().dark : currentAccentMeta().light
    Behavior on accent { ColorAnimation { duration: 320; easing.type: Easing.OutCubic } }

    property color accentHover: isDark ? currentAccentMeta().darkHover : currentAccentMeta().lightHover
    Behavior on accentHover { ColorAnimation { duration: 320; easing.type: Easing.OutCubic } }

    property color accentSecondary: isDark ? currentAccentMeta().darkSec : currentAccentMeta().lightSec
    Behavior on accentSecondary { ColorAnimation { duration: 320; easing.type: Easing.OutCubic } }

    property color accentViolet: isDark ? "#A78BFA" : "#8B5CF6"
    Behavior on accentViolet { ColorAnimation { duration: 280; easing.type: Easing.OutCubic } }

    readonly property color accentSoft: Qt.rgba(accent.r, accent.g, accent.b,
        liquidGlass ? (isDark ? 0.22 : 0.14) : (isDark ? 0.17 : 0.11))

    // Canvas & Ambient Accents (harmonized with current accent & dark/light mode)
    property color windowBg: isDark ? "#0B101A" : "#EEF3FB"
    Behavior on windowBg { ColorAnimation { duration: 300; easing.type: Easing.OutCubic } }

    property color orbTopLeft: isDark
        ? Qt.tint("#1E293B", Qt.rgba(accent.r, accent.g, accent.b, 0.58))
        : Qt.tint("#E0E7FF", Qt.rgba(accent.r, accent.g, accent.b, 0.44))
    Behavior on orbTopLeft { ColorAnimation { duration: 420; easing.type: Easing.OutCubic } }

    property color orbBottomRight: isDark
        ? Qt.tint("#0F2A3D", Qt.rgba(accentSecondary.r, accentSecondary.g, accentSecondary.b, 0.52))
        : Qt.tint("#DBEAFE", Qt.rgba(accentSecondary.r, accentSecondary.g, accentSecondary.b, 0.42))
    Behavior on orbBottomRight { ColorAnimation { duration: 420; easing.type: Easing.OutCubic } }

    property color orbCenter: isDark
        ? Qt.tint("#2A1D47", Qt.rgba(accent.r, accent.g, accent.b, 0.35))
        : Qt.tint("#F3E8FF", Qt.rgba(accent.r, accent.g, accent.b, 0.26))
    Behavior on orbCenter { ColorAnimation { duration: 420; easing.type: Easing.OutCubic } }

    // Surface tokens — seamlessly morph between Frosted Glass and ultra-clear Crystal Liquid Glass
    property color sidebarBg: liquidGlass
        ? (isDark ? Qt.rgba(0.09, 0.12, 0.20, 0.22) : Qt.rgba(1.0, 1.0, 1.0, 0.18))
        : (isDark ? Qt.rgba(0.08, 0.11, 0.17, 0.84) : Qt.rgba(0.99, 0.99, 1.0, 0.78))
    Behavior on sidebarBg { ColorAnimation { duration: 280; easing.type: Easing.OutCubic } }

    property color glassBg: liquidGlass
        ? (isDark ? Qt.rgba(0.11, 0.15, 0.24, 0.18) : Qt.rgba(1.0, 1.0, 1.0, 0.16))
        : (isDark ? Qt.rgba(0.11, 0.14, 0.21, 0.78) : Qt.rgba(1.0, 1.0, 1.0, 0.80))
    Behavior on glassBg { ColorAnimation { duration: 280; easing.type: Easing.OutCubic } }

    property color glassElevated: liquidGlass
        ? (isDark ? Qt.rgba(0.16, 0.21, 0.31, 0.34) : Qt.rgba(1.0, 1.0, 1.0, 0.36))
        : (isDark ? Qt.rgba(0.14, 0.18, 0.27, 0.90) : Qt.rgba(1.0, 1.0, 1.0, 0.94))
    Behavior on glassElevated { ColorAnimation { duration: 260; easing.type: Easing.OutCubic } }

    property color glassSubtle: liquidGlass
        ? (isDark ? Qt.rgba(0.16, 0.21, 0.31, 0.18) : Qt.rgba(1.0, 1.0, 1.0, 0.22))
        : (isDark ? Qt.rgba(0.16, 0.20, 0.29, 0.56) : Qt.rgba(0.95, 0.97, 1.0, 0.68))
    Behavior on glassSubtle { ColorAnimation { duration: 260; easing.type: Easing.OutCubic } }

    readonly property color glassBorder: liquidGlass
        ? (isDark ? Qt.rgba(1.0, 1.0, 1.0, 0.22) : Qt.rgba(1.0, 1.0, 1.0, 0.68))
        : (isDark ? Qt.rgba(1.0, 1.0, 1.0, 0.09) : Qt.rgba(accent.r, accent.g, accent.b, 0.13))

    readonly property color hairline: liquidGlass
        ? (isDark ? Qt.rgba(1.0, 1.0, 1.0, 0.14) : Qt.rgba(0.10, 0.14, 0.24, 0.10))
        : (isDark ? Qt.rgba(1.0, 1.0, 1.0, 0.08) : Qt.rgba(0.06, 0.09, 0.16, 0.08))

    // Liquid Glass Optical Specular Tokens
    readonly property color liquidRimBright: isDark ? Qt.rgba(1.0, 1.0, 1.0, 0.62) : Qt.rgba(1.0, 1.0, 1.0, 0.94)
    readonly property color liquidRimSecondary: isDark ? Qt.rgba(1.0, 1.0, 1.0, 0.34) : Qt.rgba(1.0, 1.0, 1.0, 0.66)
    readonly property color liquidRimSoft: isDark ? Qt.rgba(1.0, 1.0, 1.0, 0.08) : Qt.rgba(1.0, 1.0, 1.0, 0.20)
    readonly property color liquidSheenTop: isDark ? Qt.rgba(1.0, 1.0, 1.0, 0.16) : Qt.rgba(1.0, 1.0, 1.0, 0.52)
    readonly property color liquidTintBounce: Qt.rgba(accent.r, accent.g, accent.b, isDark ? 0.16 : 0.11)
    readonly property color liquidOuterShadow: isDark ? Qt.rgba(0.0, 0.0, 0.0, 0.34) : Qt.rgba(0.10, 0.16, 0.30, 0.09)

    // Typography
    property color textPrimary: isDark ? "#F1F5F9" : "#0F172A"
    Behavior on textPrimary { ColorAnimation { duration: 240 } }

    property color textSecondary: isDark ? "#94A3B8" : "#475569"
    Behavior on textSecondary { ColorAnimation { duration: 240 } }

    property color textMuted: isDark ? "#64748B" : "#94A3B8"
    Behavior on textMuted { ColorAnimation { duration: 240 } }

    // Semantic Status Palette
    readonly property color success: isDark ? "#34D399" : "#10B981"
    readonly property color successSoft: isDark ? Qt.rgba(0.20, 0.83, 0.60, 0.17) : Qt.rgba(0.06, 0.73, 0.51, 0.12)

    readonly property color warning: isDark ? "#FBBF24" : "#F59E0B"
    readonly property color warningSoft: isDark ? Qt.rgba(0.98, 0.75, 0.14, 0.17) : Qt.rgba(0.96, 0.62, 0.04, 0.13)

    readonly property color danger: isDark ? "#F87171" : "#EF4444"
    readonly property color dangerSoft: isDark ? Qt.rgba(0.97, 0.44, 0.44, 0.17) : Qt.rgba(0.94, 0.27, 0.27, 0.12)

    property color inputBg: liquidGlass
        ? (isDark ? Qt.rgba(0.08, 0.11, 0.18, 0.58) : Qt.rgba(1.0, 1.0, 1.0, 0.66))
        : (isDark ? Qt.rgba(0.07, 0.09, 0.14, 0.85) : Qt.rgba(1.0, 1.0, 1.0, 0.90))
    Behavior on inputBg { ColorAnimation { duration: 240 } }

    readonly property color inputBorder: isDark
        ? Qt.rgba(1.0, 1.0, 1.0, liquidGlass ? 0.18 : 0.12)
        : Qt.rgba(accent.r, accent.g, accent.b, liquidGlass ? 0.26 : 0.18)

    readonly property color tooltipBg: isDark ? "#1E293B" : "#0F172A"

    // Same-RGB transparent tokens to avoid black/gray interpolation flashes in ColorAnimation
    readonly property color navIdle: Qt.rgba(accent.r, accent.g, accent.b, 0.0)
    readonly property color navHover: Qt.rgba(accent.r, accent.g, accent.b, isDark ? 0.13 : 0.09)
    readonly property color navActive: Qt.rgba(accent.r, accent.g, accent.b, isDark ? 0.22 : 0.15)

    // Modal frosted / Liquid Glass rim & content window tokens
    property color modalSurface: liquidGlass
        ? (isDark ? Qt.rgba(0.09, 0.12, 0.20, 0.80) : Qt.rgba(0.99, 0.995, 1.0, 0.80))
        : (isDark ? Qt.rgba(0.095, 0.125, 0.19, 0.985) : Qt.rgba(0.995, 0.998, 1.0, 0.985))
    Behavior on modalSurface { ColorAnimation { duration: 240 } }

    property color modalRimFill: liquidGlass
        ? (isDark ? Qt.rgba(1.0, 1.0, 1.0, 0.08) : Qt.rgba(1.0, 1.0, 1.0, 0.24))
        : (isDark ? Qt.rgba(0.18, 0.24, 0.36, 0.42) : Qt.rgba(1.0, 1.0, 1.0, 0.56))
    Behavior on modalRimFill { ColorAnimation { duration: 240 } }

    readonly property color modalRimBorder: liquidGlass
        ? (isDark ? Qt.rgba(1.0, 1.0, 1.0, 0.32) : Qt.rgba(1.0, 1.0, 1.0, 0.82))
        : (isDark ? Qt.rgba(1.0, 1.0, 1.0, 0.16) : Qt.rgba(accent.r, accent.g, accent.b, 0.22))

    readonly property color modalInnerBorder: isDark
        ? Qt.rgba(1.0, 1.0, 1.0, liquidGlass ? 0.20 : 0.12)
        : Qt.rgba(accent.r, accent.g, accent.b, liquidGlass ? 0.22 : 0.16)

    readonly property color modalBackdropScrim: isDark ? Qt.rgba(0.03, 0.05, 0.09, 0.52) : Qt.rgba(0.84, 0.88, 0.95, 0.44)
}

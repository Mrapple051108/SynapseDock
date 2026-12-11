import QtQuick
import QtQuick.Shapes
import AgentManage

Item {
    id: root
    property string themeId: Theme.backgroundTheme
    property string activePlatformId: "antigravity"
    property string activeSection: "skills" // skills | prompt | quota | rag
    property bool liquidBoost: Theme.liquidGlass

    // Discrete indices
    readonly property int platIndex: activePlatformId === "codex" ? 1 : (activePlatformId === "dsh" ? 2 : 0)
    readonly property int secIndex: {
        if (activeSection === "prompt") return 1
        if (activeSection === "quota") return 2
        if (activeSection === "rag") return 3
        return 0
    }

    // Smooth GPU-driven motion axes (strong nonlinear ease-out glide; 0% idle cost once settled!)
    property real pShift: platIndex === 0 ? -1.0 : (platIndex === 1 ? 0.15 : 1.0)
    property real sShift: secIndex === 0 ? -1.0 : (secIndex === 1 ? -0.25 : (secIndex === 2 ? 0.45 : 1.0))

    // Signature per-workspace focal anchors & mood angles
    property real secFocusX: secIndex === 0 ? 0.22 : (secIndex === 1 ? 0.68 : (secIndex === 2 ? 0.78 : 0.28))
    property real secFocusY: secIndex === 0 ? 0.24 : (secIndex === 1 ? 0.20 : (secIndex === 2 ? 0.74 : 0.76))
    property real secTilt:   secIndex === 0 ? -1.0 : (secIndex === 1 ? 0.45 : (secIndex === 2 ? -0.55 : 1.0))
    property real secBreath: secIndex === 0 ? 1.00 : (secIndex === 1 ? 1.08 : (secIndex === 2 ? 0.94 : 1.12))

    Behavior on pShift    { NumberAnimation { duration: 680; easing.type: Easing.BezierSpline; easing.bezierCurve: [0.14, 1.05, 0.22, 1.0, 1.0, 1.0] } }
    Behavior on sShift    { NumberAnimation { duration: 720; easing.type: Easing.BezierSpline; easing.bezierCurve: [0.14, 1.05, 0.22, 1.0, 1.0, 1.0] } }
    Behavior on secFocusX { NumberAnimation { duration: 760; easing.type: Easing.BezierSpline; easing.bezierCurve: [0.16, 1.04, 0.24, 1.0, 1.0, 1.0] } }
    Behavior on secFocusY { NumberAnimation { duration: 760; easing.type: Easing.BezierSpline; easing.bezierCurve: [0.16, 1.04, 0.24, 1.0, 1.0, 1.0] } }
    Behavior on secTilt   { NumberAnimation { duration: 720; easing.type: Easing.BezierSpline; easing.bezierCurve: [0.14, 1.05, 0.22, 1.0, 1.0, 1.0] } }
    Behavior on secBreath { NumberAnimation { duration: 700; easing.type: Easing.OutCubic } }

    // Base adaptive canvas
    Rectangle {
        anchors.fill: parent
        color: Theme.windowBg
        Behavior on color { ColorAnimation { duration: 300; easing.type: Easing.OutCubic } }
    }

    // =========================================================================
    // 1. Aurora Orbs (流光几何) — Full orbital & quadrant rearrangement
    // =========================================================================
    Item {
        id: auroraLayer
        anchors.fill: parent
        opacity: root.themeId === "aurora" ? 1.0 : 0.0
        visible: opacity > 0.01
        Behavior on opacity { NumberAnimation { duration: 420; easing.type: Easing.OutCubic } }

        // Orb 1 (Primary — tracks active workspace focus + platform sweep)
        Rectangle {
            width: Math.max(520, root.width * 0.48)
            height: width
            radius: width / 2
            x: root.width * (root.secFocusX - 0.16) + root.pShift * 92 - width * 0.34
            y: root.height * (root.secFocusY - 0.12) - height * 0.36
            scale: root.secBreath
            opacity: (Theme.isDark ? 0.42 : 0.56) * (root.liquidBoost ? 1.22 : 1.0)
            Behavior on opacity { NumberAnimation { duration: 320 } }
            gradient: Gradient {
                GradientStop { position: 0.0; color: Theme.orbTopLeft }
                GradientStop { position: 0.65; color: Qt.rgba(Theme.orbTopLeft.r, Theme.orbTopLeft.g, Theme.orbTopLeft.b, 0.22) }
                GradientStop { position: 1.0; color: "transparent" }
            }
        }

        // Orb 2 (Secondary — counter-orbits opposite workspace quadrant)
        Rectangle {
            width: Math.max(560, root.width * 0.52)
            height: width
            radius: width / 2
            x: root.width * (1.06 - root.secFocusX) - root.pShift * 78 - width * 0.52
            y: root.height * (1.04 - root.secFocusY) - height * 0.52
            scale: 2.02 - root.secBreath
            opacity: (Theme.isDark ? 0.38 : 0.52) * (root.liquidBoost ? 1.24 : 1.0)
            Behavior on opacity { NumberAnimation { duration: 320 } }
            gradient: Gradient {
                GradientStop { position: 0.0; color: Theme.orbBottomRight }
                GradientStop { position: 0.65; color: Qt.rgba(Theme.orbBottomRight.r, Theme.orbBottomRight.g, Theme.orbBottomRight.b, 0.20) }
                GradientStop { position: 1.0; color: "transparent" }
            }
        }

        // Orb 3 (Tertiary Violet — sweeping center-axis counterbalance)
        Rectangle {
            width: Math.max(440, root.width * 0.38)
            height: width
            radius: width / 2
            x: root.width * (0.46 + root.pShift * 0.13 - root.secTilt * 0.11) - width * 0.42
            y: root.height * (0.36 + root.sShift * 0.18 + root.pShift * 0.06) - height * 0.42
            scale: 0.94 + Math.abs(root.secTilt) * 0.10
            opacity: (Theme.isDark ? 0.32 : 0.44) * (root.liquidBoost ? 1.25 : 1.0)
            Behavior on opacity { NumberAnimation { duration: 320 } }
            gradient: Gradient {
                GradientStop { position: 0.0; color: Theme.orbCenter }
                GradientStop { position: 1.0; color: "transparent" }
            }
        }
    }

    // =========================================================================
    // 2. Liquid Silk Mesh (液态丝绸) — 100% GPU Bezier Ribbons + Radial Pools
    // =========================================================================
    Item {
        id: silkLayer
        anchors.fill: parent
        opacity: root.themeId === "silk" ? 1.0 : 0.0
        visible: opacity > 0.01
        Behavior on opacity { NumberAnimation { duration: 420; easing.type: Easing.OutCubic } }

        readonly property real mult: root.liquidBoost ? 1.28 : 1.0

        // Deep atmospheric base gradient
        Rectangle {
            anchors.fill: parent
            gradient: Gradient {
                orientation: Gradient.Horizontal
                GradientStop { position: 0.0; color: Theme.isDark ? "#0A0F1C" : "#EDF2FC" }
                GradientStop { position: 0.5; color: Theme.isDark ? "#101829" : "#F5F7FE" }
                GradientStop { position: 1.0; color: Theme.isDark ? "#0A1320" : "#E8F3FA" }
            }
        }

        // Soft GPU Radial Color Pools that glide across platform & workspace switches
        Shape {
            id: silkPoolsShape
            anchors.fill: parent
            visible: silkLayer.visible && width > 2 && height > 2

            // Pool 1 (Primary)
            ShapePath {
                strokeWidth: -1
                fillGradient: RadialGradient {
                    centerX: silkPoolsShape.width * (0.20 + root.pShift * 0.12 + (root.secFocusX - 0.5) * 0.28)
                    centerY: silkPoolsShape.height * (0.26 + (root.secFocusY - 0.5) * 0.32)
                    focalX: centerX
                    focalY: centerY
                    centerRadius: Math.max(silkPoolsShape.width, silkPoolsShape.height) * 0.56 * root.secBreath
                    GradientStop { position: 0.0; color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, Math.min(0.82, (Theme.isDark ? 0.34 : 0.28) * silkLayer.mult)) }
                    GradientStop { position: 0.55; color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, Math.min(0.42, (Theme.isDark ? 0.14 : 0.12) * silkLayer.mult)) }
                    GradientStop { position: 1.0; color: "transparent" }
                }
                startX: 0; startY: 0
                PathLine { x: silkPoolsShape.width; y: 0 }
                PathLine { x: silkPoolsShape.width; y: silkPoolsShape.height }
                PathLine { x: 0; y: silkPoolsShape.height }
                PathLine { x: 0; y: 0 }
            }

            // Pool 2 (Secondary)
            ShapePath {
                strokeWidth: -1
                fillGradient: RadialGradient {
                    centerX: silkPoolsShape.width * (0.80 - root.pShift * 0.11 - (root.secFocusX - 0.5) * 0.26)
                    centerY: silkPoolsShape.height * (0.72 - (root.secFocusY - 0.5) * 0.30)
                    focalX: centerX
                    focalY: centerY
                    centerRadius: Math.max(silkPoolsShape.width, silkPoolsShape.height) * 0.60
                    GradientStop { position: 0.0; color: Qt.rgba(Theme.accentSecondary.r, Theme.accentSecondary.g, Theme.accentSecondary.b, Math.min(0.80, (Theme.isDark ? 0.30 : 0.26) * silkLayer.mult)) }
                    GradientStop { position: 0.55; color: Qt.rgba(Theme.accentSecondary.r, Theme.accentSecondary.g, Theme.accentSecondary.b, Math.min(0.38, (Theme.isDark ? 0.13 : 0.11) * silkLayer.mult)) }
                    GradientStop { position: 1.0; color: "transparent" }
                }
                startX: 0; startY: 0
                PathLine { x: silkPoolsShape.width; y: 0 }
                PathLine { x: silkPoolsShape.width; y: silkPoolsShape.height }
                PathLine { x: 0; y: silkPoolsShape.height }
                PathLine { x: 0; y: 0 }
            }

            // Pool 3 (Violet accent)
            ShapePath {
                strokeWidth: -1
                fillGradient: RadialGradient {
                    centerX: silkPoolsShape.width * (0.52 + root.pShift * 0.09 + root.secTilt * 0.10)
                    centerY: silkPoolsShape.height * (0.24 + root.sShift * 0.18)
                    focalX: centerX
                    focalY: centerY
                    centerRadius: Math.max(silkPoolsShape.width, silkPoolsShape.height) * 0.44
                    GradientStop { position: 0.0; color: Qt.rgba(Theme.accentViolet.r, Theme.accentViolet.g, Theme.accentViolet.b, Math.min(0.75, (Theme.isDark ? 0.24 : 0.20) * silkLayer.mult)) }
                    GradientStop { position: 0.55; color: Qt.rgba(Theme.accentViolet.r, Theme.accentViolet.g, Theme.accentViolet.b, Math.min(0.32, (Theme.isDark ? 0.10 : 0.08) * silkLayer.mult)) }
                    GradientStop { position: 1.0; color: "transparent" }
                }
                startX: 0; startY: 0
                PathLine { x: silkPoolsShape.width; y: 0 }
                PathLine { x: silkPoolsShape.width; y: silkPoolsShape.height }
                PathLine { x: 0; y: silkPoolsShape.height }
                PathLine { x: 0; y: 0 }
            }
        }

        // Live GPU CurveRenderer Silk Ribbons — morph pitch, crest & wave inversion on platform/workspace switches!
        Shape {
            id: silkRibbons
            anchors.fill: parent
            preferredRendererType: Shape.CurveRenderer
            visible: silkLayer.visible && width > 2 && height > 2

            readonly property real w: width
            readonly property real h: height
            readonly property real px: root.pShift * w * 0.09
            readonly property real sy: root.sShift * h * 0.14
            readonly property real tiltY: root.secTilt * h * 0.16

            // Ribbon 1 Fill (Accent -> Secondary)
            readonly property real r1Y0: h * 0.62 - tiltY * 0.85
            readonly property real r1Y1: h * 0.20 + tiltY * 0.85
            readonly property real r1C1Y: h * 0.22 + sy * 0.95
            readonly property real r1C2Y: h * 0.72 - sy * 0.90
            readonly property real r1Thick: h * 0.27
            readonly property real r1Alpha: Math.min(0.45, (Theme.isDark ? 0.24 : 0.22) * silkLayer.mult)

            ShapePath {
                strokeWidth: -1
                fillGradient: LinearGradient {
                    x1: 0; y1: silkRibbons.r1Y0
                    x2: silkRibbons.w; y2: silkRibbons.r1Y1 + silkRibbons.r1Thick
                    GradientStop { position: 0.0; color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, silkRibbons.r1Alpha * 0.15) }
                    GradientStop { position: 0.35; color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, silkRibbons.r1Alpha) }
                    GradientStop { position: 0.68; color: Qt.rgba(Theme.accentSecondary.r, Theme.accentSecondary.g, Theme.accentSecondary.b, silkRibbons.r1Alpha * 0.92) }
                    GradientStop { position: 1.0; color: Qt.rgba(Theme.accentSecondary.r, Theme.accentSecondary.g, Theme.accentSecondary.b, silkRibbons.r1Alpha * 0.12) }
                }
                startX: -40; startY: silkRibbons.r1Y0
                PathCubic {
                    control1X: silkRibbons.w * 0.32 + silkRibbons.px; control1Y: silkRibbons.r1C1Y
                    control2X: silkRibbons.w * 0.68 - silkRibbons.px; control2Y: silkRibbons.r1C2Y
                    x: silkRibbons.w + 40; y: silkRibbons.r1Y1
                }
                PathLine { x: silkRibbons.w + 40; y: silkRibbons.r1Y1 + silkRibbons.r1Thick }
                PathCubic {
                    control1X: silkRibbons.w * 0.65 - silkRibbons.px; control1Y: silkRibbons.r1C2Y + silkRibbons.r1Thick * 1.12
                    control2X: silkRibbons.w * 0.35 + silkRibbons.px; control2Y: silkRibbons.r1C1Y + silkRibbons.r1Thick * 0.88
                    x: -40; y: silkRibbons.r1Y0 + silkRibbons.r1Thick * 0.9
                }
            }

            // Ribbon 1 Luminous Specular Ridge
            ShapePath {
                fillColor: "transparent"
                strokeColor: Theme.isDark ? Qt.rgba(1, 1, 1, 0.16) : Qt.rgba(1, 1, 1, 0.62)
                strokeWidth: 1.6
                startX: -40; startY: silkRibbons.r1Y0
                PathCubic {
                    control1X: silkRibbons.w * 0.32 + silkRibbons.px; control1Y: silkRibbons.r1C1Y
                    control2X: silkRibbons.w * 0.68 - silkRibbons.px; control2Y: silkRibbons.r1C2Y
                    x: silkRibbons.w + 40; y: silkRibbons.r1Y1
                }
            }

            // Ribbon 2 Fill (Counter-weaving Violet -> Accent)
            readonly property real r2Y0: h * 0.26 + tiltY * 0.72
            readonly property real r2Y1: h * 0.74 - tiltY * 0.72
            readonly property real r2C1Y: h * 0.66 - sy * 0.85
            readonly property real r2C2Y: h * 0.16 + sy * 0.85
            readonly property real r2Thick: h * 0.23
            readonly property real r2Alpha: Math.min(0.40, (Theme.isDark ? 0.20 : 0.18) * silkLayer.mult)

            ShapePath {
                strokeWidth: -1
                fillGradient: LinearGradient {
                    x1: 0; y1: silkRibbons.r2Y0
                    x2: silkRibbons.w; y2: silkRibbons.r2Y1 + silkRibbons.r2Thick
                    GradientStop { position: 0.0; color: Qt.rgba(Theme.accentViolet.r, Theme.accentViolet.g, Theme.accentViolet.b, silkRibbons.r2Alpha * 0.15) }
                    GradientStop { position: 0.36; color: Qt.rgba(Theme.accentViolet.r, Theme.accentViolet.g, Theme.accentViolet.b, silkRibbons.r2Alpha) }
                    GradientStop { position: 0.70; color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, silkRibbons.r2Alpha * 0.90) }
                    GradientStop { position: 1.0; color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, silkRibbons.r2Alpha * 0.12) }
                }
                startX: -40; startY: silkRibbons.r2Y0
                PathCubic {
                    control1X: silkRibbons.w * 0.34 - silkRibbons.px * 0.85; control1Y: silkRibbons.r2C1Y
                    control2X: silkRibbons.w * 0.66 + silkRibbons.px * 0.85; control2Y: silkRibbons.r2C2Y
                    x: silkRibbons.w + 40; y: silkRibbons.r2Y1
                }
                PathLine { x: silkRibbons.w + 40; y: silkRibbons.r2Y1 + silkRibbons.r2Thick }
                PathCubic {
                    control1X: silkRibbons.w * 0.64 + silkRibbons.px * 0.85; control1Y: silkRibbons.r2C2Y + silkRibbons.r2Thick * 1.10
                    control2X: silkRibbons.w * 0.36 - silkRibbons.px * 0.85; control2Y: silkRibbons.r2C1Y + silkRibbons.r2Thick * 0.88
                    x: -40; y: silkRibbons.r2Y0 + silkRibbons.r2Thick * 0.92
                }
            }

            // Ribbon 2 Luminous Specular Ridge
            ShapePath {
                fillColor: "transparent"
                strokeColor: Theme.isDark ? Qt.rgba(1, 1, 1, 0.13) : Qt.rgba(1, 1, 1, 0.54)
                strokeWidth: 1.4
                startX: -40; startY: silkRibbons.r2Y0
                PathCubic {
                    control1X: silkRibbons.w * 0.34 - silkRibbons.px * 0.85; control1Y: silkRibbons.r2C1Y
                    control2X: silkRibbons.w * 0.66 + silkRibbons.px * 0.85; control2Y: silkRibbons.r2C2Y
                    x: silkRibbons.w + 40; y: silkRibbons.r2Y1
                }
            }

            // Ribbon 3 Fill (Lower horizon silk wave)
            readonly property real r3Y0: h * 0.84 - sy * 0.45
            readonly property real r3Y1: h * 0.46 + sy * 0.45
            readonly property real r3C1Y: h * 0.56 + tiltY * 0.55
            readonly property real r3C2Y: h * 0.88 - tiltY * 0.55
            readonly property real r3Thick: h * 0.19
            readonly property real r3Alpha: Math.min(0.36, (Theme.isDark ? 0.18 : 0.16) * silkLayer.mult)

            ShapePath {
                strokeWidth: -1
                fillGradient: LinearGradient {
                    x1: 0; y1: silkRibbons.r3Y0
                    x2: silkRibbons.w; y2: silkRibbons.r3Y1 + silkRibbons.r3Thick
                    GradientStop { position: 0.0; color: Qt.rgba(Theme.accentSecondary.r, Theme.accentSecondary.g, Theme.accentSecondary.b, silkRibbons.r3Alpha * 0.15) }
                    GradientStop { position: 0.40; color: Qt.rgba(Theme.accentSecondary.r, Theme.accentSecondary.g, Theme.accentSecondary.b, silkRibbons.r3Alpha) }
                    GradientStop { position: 0.72; color: Qt.rgba(Theme.accentViolet.r, Theme.accentViolet.g, Theme.accentViolet.b, silkRibbons.r3Alpha * 0.90) }
                    GradientStop { position: 1.0; color: Qt.rgba(Theme.accentViolet.r, Theme.accentViolet.g, Theme.accentViolet.b, silkRibbons.r3Alpha * 0.10) }
                }
                startX: -40; startY: silkRibbons.r3Y0
                PathCubic {
                    control1X: silkRibbons.w * 0.30 + silkRibbons.px * 0.65; control1Y: silkRibbons.r3C1Y
                    control2X: silkRibbons.w * 0.70 - silkRibbons.px * 0.65; control2Y: silkRibbons.r3C2Y
                    x: silkRibbons.w + 40; y: silkRibbons.r3Y1
                }
                PathLine { x: silkRibbons.w + 40; y: silkRibbons.r3Y1 + silkRibbons.r3Thick }
                PathCubic {
                    control1X: silkRibbons.w * 0.68 - silkRibbons.px * 0.65; control1Y: silkRibbons.r3C2Y + silkRibbons.r3Thick
                    control2X: silkRibbons.w * 0.32 + silkRibbons.px * 0.65; control2Y: silkRibbons.r3C1Y + silkRibbons.r3Thick
                    x: -40; y: silkRibbons.r3Y0 + silkRibbons.r3Thick
                }
            }
        }
    }

    // =========================================================================
    // 3. Prismatic Beams (棱镜折射) — Sweeping Refractive Beams & Rotating Facets
    // =========================================================================
    Item {
        id: prismLayer
        anchors.fill: parent
        opacity: root.themeId === "prism" ? 1.0 : 0.0
        visible: opacity > 0.01
        clip: true
        Behavior on opacity { NumberAnimation { duration: 420; easing.type: Easing.OutCubic } }

        readonly property real mult: root.liquidBoost ? 1.25 : 1.0

        // Cool crystalline backdrop
        Rectangle {
            anchors.fill: parent
            gradient: Gradient {
                GradientStop { position: 0.0; color: Theme.isDark ? "#090E18" : "#EEF3FC" }
                GradientStop { position: 1.0; color: Theme.isDark ? "#111A2C" : "#E4ECF9" }
            }
        }

        // 3 Sweeping Diagonal Refractive Crystal Beams (fan angles & slide across screen!)
        Repeater {
            model: 3
            delegate: Rectangle {
                id: beam
                readonly property real baseFrac: index === 0 ? 0.14 : (index === 1 ? 0.44 : 0.72)
                readonly property real dirSign: index === 2 ? -0.65 : (index === 1 ? 0.65 : 1.0)
                readonly property color beamCol: index === 0 ? Theme.accent : (index === 1 ? Theme.accentSecondary : Theme.accentViolet)
                readonly property real baseAlpha: (index === 0 ? (Theme.isDark ? 0.26 : 0.22) : (index === 1 ? (Theme.isDark ? 0.23 : 0.19) : (Theme.isDark ? 0.20 : 0.16))) * prismLayer.mult

                width: root.width * (index === 0 ? 0.28 : (index === 1 ? 0.21 : 0.24))
                height: root.height * 1.85
                x: root.width * baseFrac + root.pShift * 88 * dirSign + root.sShift * 54 * (index - 1) - width * 0.5
                y: -root.height * 0.42
                rotation: -16 + (index - 1) * 4.5 + root.pShift * 6.5 + root.secTilt * 10.5
                transformOrigin: Item.Center

                gradient: Gradient {
                    GradientStop { position: 0.0; color: Qt.rgba(beam.beamCol.r, beam.beamCol.g, beam.beamCol.b, Math.min(0.62, beam.baseAlpha * 1.12)) }
                    GradientStop { position: 0.55; color: Qt.rgba(beam.beamCol.r, beam.beamCol.g, beam.beamCol.b, Math.min(0.36, beam.baseAlpha * 0.55)) }
                    GradientStop { position: 1.0; color: Qt.rgba(beam.beamCol.r, beam.beamCol.g, beam.beamCol.b, 0.02) }
                }

                // Crisp caustic leading edge highlight
                Rectangle {
                    width: 1.3
                    anchors.top: parent.top
                    anchors.bottom: parent.bottom
                    anchors.left: parent.left
                    color: Theme.isDark ? Qt.rgba(1, 1, 1, 0.16) : Qt.rgba(1, 1, 1, 0.68)
                }
            }
        }

        // Primary Rotating Luminous Diamond Facet (glides & rotates across workspaces!)
        Rectangle {
            id: primaryFacet
            readonly property real sz: Math.min(root.width, root.height) * 0.34
            width: sz
            height: sz
            radius: 16
            x: root.width * (0.28 + root.secFocusX * 0.52 - root.pShift * 0.07) - width * 0.5
            y: root.height * (0.18 + root.secFocusY * 0.50) - height * 0.5
            rotation: 30 + root.secIndex * 38 + root.pShift * 16
            scale: root.secBreath
            Behavior on rotation { NumberAnimation { duration: 760; easing.type: Easing.BezierSpline; easing.bezierCurve: [0.14, 1.06, 0.22, 1.0, 1.0, 1.0] } }

            gradient: Gradient {
                GradientStop { position: 0.0; color: Theme.isDark ? Qt.rgba(1, 1, 1, 0.13) : Qt.rgba(1, 1, 1, 0.58) }
                GradientStop { position: 0.6; color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, Theme.isDark ? 0.08 : 0.10) }
                GradientStop { position: 1.0; color: "transparent" }
            }
            border.width: 1.1
            border.color: Theme.isDark ? Qt.rgba(1, 1, 1, 0.15) : Qt.rgba(1, 1, 1, 0.68)
        }

        // Secondary Counter-Rotating Crystal Shard
        Rectangle {
            id: secondaryFacet
            readonly property real sz: Math.min(root.width, root.height) * 0.21
            width: sz
            height: sz
            radius: 12
            x: root.width * (0.86 - root.secFocusX * 0.56 + root.pShift * 0.08) - width * 0.5
            y: root.height * (0.86 - root.secFocusY * 0.48) - height * 0.5
            rotation: -22 - root.secIndex * 42 - root.pShift * 20
            scale: 2.02 - root.secBreath
            Behavior on rotation { NumberAnimation { duration: 780; easing.type: Easing.BezierSpline; easing.bezierCurve: [0.14, 1.06, 0.22, 1.0, 1.0, 1.0] } }

            gradient: Gradient {
                GradientStop { position: 0.0; color: Qt.rgba(Theme.accentSecondary.r, Theme.accentSecondary.g, Theme.accentSecondary.b, Theme.isDark ? 0.16 : 0.20) }
                GradientStop { position: 1.0; color: "transparent" }
            }
            border.width: 1.0
            border.color: Theme.isDark ? Qt.rgba(1, 1, 1, 0.12) : Qt.rgba(1, 1, 1, 0.58)
        }
    }

    // =========================================================================
    // 4. Starlight Horizon (星穹微光) — 3D Depth-Parallax Stars & Rotating Orbits
    // =========================================================================
    Item {
        id: starLayer
        anchors.fill: parent
        opacity: root.themeId === "starfield" ? 1.0 : 0.0
        visible: opacity > 0.01
        clip: true
        Behavior on opacity { NumberAnimation { duration: 420; easing.type: Easing.OutCubic } }

        readonly property real mult: root.liquidBoost ? 1.25 : 1.0
        readonly property real polarX: width * (0.50 + root.pShift * 0.16 + (root.secFocusX - 0.5) * 0.24)
        readonly property real polarY: height * (1.06 - root.sShift * 0.09)

        // Vertical celestial gradient
        Rectangle {
            anchors.fill: parent
            gradient: Gradient {
                GradientStop { position: 0.0; color: Theme.isDark ? "#070B14" : "#E9F0FB" }
                GradientStop { position: 0.65; color: Theme.isDark ? "#0D1426" : "#F3F6FD" }
                GradientStop { position: 1.0; color: Theme.isDark ? "#121E36" : "#DCE8FA" }
            }
        }

        // Gliding Horizon Polar Glow (GPU RadialGradient)
        Shape {
            id: polarGlowShape
            anchors.fill: parent
            visible: starLayer.visible && width > 2 && height > 2

            ShapePath {
                strokeWidth: -1
                fillGradient: RadialGradient {
                    centerX: starLayer.polarX
                    centerY: starLayer.polarY
                    focalX: centerX
                    focalY: centerY
                    centerRadius: Math.max(starLayer.width, starLayer.height) * 0.78 * root.secBreath
                    GradientStop { position: 0.0; color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, Math.min(0.62, (Theme.isDark ? 0.44 : 0.36) * starLayer.mult)) }
                    GradientStop { position: 0.45; color: Qt.rgba(Theme.accentSecondary.r, Theme.accentSecondary.g, Theme.accentSecondary.b, Math.min(0.32, (Theme.isDark ? 0.21 : 0.19) * starLayer.mult)) }
                    GradientStop { position: 1.0; color: "transparent" }
                }
                startX: 0; startY: 0
                PathLine { x: polarGlowShape.width; y: 0 }
                PathLine { x: polarGlowShape.width; y: polarGlowShape.height }
                PathLine { x: 0; y: polarGlowShape.height }
                PathLine { x: 0; y: 0 }
            }
        }

        // Concentric Orbital Rings with Rotating Glowing Satellite Nodes!
        Repeater {
            model: 4
            delegate: Item {
                readonly property real rad: Math.min(starLayer.width, starLayer.height) * (0.28 + (index + 1) * 0.20) * (0.96 + (root.secBreath - 1.0) * (0.4 + index * 0.18))
                width: rad * 2
                height: rad * 2
                x: starLayer.polarX - rad
                y: starLayer.polarY - rad
                rotation: (index % 2 === 0 ? 1 : -1) * (root.pShift * 26 + root.sShift * 34 + index * 22)

                Rectangle {
                    anchors.fill: parent
                    radius: width / 2
                    color: "transparent"
                    border.width: 1.0
                    border.color: Theme.isDark
                        ? Qt.rgba(1, 1, 1, Math.max(0.03, 0.10 - index * 0.016))
                        : Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, Math.max(0.05, 0.17 - index * 0.028))
                }

                // Glowing satellite star gliding along the top orbital arc
                Rectangle {
                    width: 4.5 + (index % 2) * 1.5
                    height: width
                    radius: width / 2
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.top: parent.top
                    anchors.topMargin: -height / 2
                    color: (index % 2 === 0) ? Theme.accent : (Theme.isDark ? "#FFFFFF" : Theme.accentSecondary)
                    opacity: Theme.isDark ? 0.82 : 0.72

                    Rectangle {
                        anchors.centerIn: parent
                        width: parent.width * 2.8
                        height: width
                        radius: width / 2
                        color: parent.color
                        opacity: 0.24
                    }
                }
            }
        }

        // Far Parallax Starfield Layer (subtle slow drift)
        Item {
            anchors.fill: parent
            transform: Translate {
                x: -root.pShift * 20 - (root.secFocusX - 0.5) * 24
                y: -root.sShift * 18 - (root.secFocusY - 0.5) * 18
            }
            Repeater {
                model: 30
                delegate: Rectangle {
                    readonly property real rx: ((index * 173 + 31) % 997) / 997.0
                    readonly property real ry: ((index * 317 + 71) % 991) / 991.0
                    readonly property real sz: 1.6 + ((index * 53) % 10) * 0.18
                    x: starLayer.width * (0.04 + rx * 0.92)
                    y: starLayer.height * (0.04 + ry * 0.78)
                    width: sz; height: sz; radius: sz / 2
                    color: (index % 5 === 0) ? Theme.accent : (Theme.isDark ? "#FFFFFF" : Theme.accentSecondary)
                    opacity: (Theme.isDark ? 0.28 : 0.24) + ((index * 29) % 10) * 0.036
                }
            }
        }

        // Near Parallax Starfield Layer (deeper 3D telescopic sweep!)
        Item {
            anchors.fill: parent
            transform: Translate {
                x: -root.pShift * 54 - (root.secFocusX - 0.5) * 62
                y: -root.sShift * 44 - (root.secFocusY - 0.5) * 46
            }
            Repeater {
                model: 24
                delegate: Rectangle {
                    readonly property real rx: ((index * 263 + 113) % 983) / 983.0
                    readonly property real ry: ((index * 419 + 59) % 977) / 977.0
                    readonly property real sz: 2.4 + ((index * 67) % 10) * 0.24
                    x: starLayer.width * (0.03 + rx * 0.94)
                    y: starLayer.height * (0.04 + ry * 0.80)
                    width: sz; height: sz; radius: sz / 2
                    color: (index % 4 === 0) ? Theme.accent : (Theme.isDark ? "#FFFFFF" : Theme.accentSecondary)
                    opacity: (Theme.isDark ? 0.42 : 0.34) + ((index * 41) % 10) * 0.042
                }
            }
        }
    }

    // =========================================================================
    // 5. Pure Minimalist (极简雾面) — Architectural Gliding Bloom & Parallax Grid
    // =========================================================================
    Item {
        id: minimalLayer
        anchors.fill: parent
        opacity: root.themeId === "minimal" ? 1.0 : 0.0
        visible: opacity > 0.01
        clip: true
        Behavior on opacity { NumberAnimation { duration: 420; easing.type: Easing.OutCubic } }

        // Architectural matte base
        Rectangle {
            anchors.fill: parent
            gradient: Gradient {
                GradientStop { position: 0.0; color: Theme.isDark ? "#0C1018" : "#F7F9FC" }
                GradientStop { position: 1.0; color: Theme.isDark ? "#121722" : "#EDF1F8" }
            }
        }

        // Whisper-quiet accent bloom migrating gracefully to active workspace quadrant
        Shape {
            id: minimalBloomShape
            anchors.fill: parent
            visible: minimalLayer.visible && width > 2 && height > 2

            ShapePath {
                strokeWidth: -1
                fillGradient: RadialGradient {
                    centerX: minimalBloomShape.width * (0.14 + (1.0 - root.secFocusX) * 0.72 + root.pShift * 0.07)
                    centerY: minimalBloomShape.height * (0.14 + root.secFocusY * 0.68)
                    focalX: centerX
                    focalY: centerY
                    centerRadius: Math.max(minimalBloomShape.width, minimalBloomShape.height) * 0.48 * root.secBreath
                    GradientStop { position: 0.0; color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, Theme.isDark ? 0.14 : 0.11) }
                    GradientStop { position: 0.55; color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, Theme.isDark ? 0.05 : 0.04) }
                    GradientStop { position: 1.0; color: "transparent" }
                }
                startX: 0; startY: 0
                PathLine { x: minimalBloomShape.width; y: 0 }
                PathLine { x: minimalBloomShape.width; y: minimalBloomShape.height }
                PathLine { x: 0; y: minimalBloomShape.height }
                PathLine { x: 0; y: 0 }
            }
        }

        // Subtle architectural hairline crosshair framing the active focal axis
        Rectangle {
            height: 1
            anchors.left: parent.left
            anchors.right: parent.right
            y: minimalLayer.height * (0.18 + root.secFocusY * 0.62)
            opacity: Theme.isDark ? 0.11 : 0.12
            gradient: Gradient {
                orientation: Gradient.Horizontal
                GradientStop { position: 0.0; color: "transparent" }
                GradientStop { position: 0.5; color: Theme.accent }
                GradientStop { position: 1.0; color: "transparent" }
            }
        }
        Rectangle {
            width: 1
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            x: minimalLayer.width * (0.18 + (1.0 - root.secFocusX) * 0.64 + root.pShift * 0.05)
            opacity: Theme.isDark ? 0.09 : 0.10
            gradient: Gradient {
                GradientStop { position: 0.0; color: "transparent" }
                GradientStop { position: 0.5; color: Theme.accent }
                GradientStop { position: 1.0; color: "transparent" }
            }
        }

        // Static painted micro-dot grid shifted smoothly via GPU Translate (zero repaint overhead!)
        Canvas {
            id: minimalDotGrid
            x: -36
            y: -36
            width: minimalLayer.width + 72
            height: minimalLayer.height + 72
            property bool dark: Theme.isDark
            onDarkChanged: if (minimalLayer.visible) requestPaint()
            onWidthChanged: if (minimalLayer.visible) requestPaint()
            onHeightChanged: if (minimalLayer.visible) requestPaint()
            Component.onCompleted: if (minimalLayer.visible) requestPaint()

            Connections {
                target: minimalLayer
                function onVisibleChanged() {
                    if (minimalLayer.visible) minimalDotGrid.requestPaint()
                }
            }

            transform: Translate {
                x: -root.pShift * 14 - (root.secFocusX - 0.5) * 14
                y: -root.sShift * 12 - (root.secFocusY - 0.5) * 12
            }

            onPaint: {
                var ctx = getContext("2d")
                ctx.reset()
                if (width <= 2 || height <= 2) return
                ctx.fillStyle = dark ? "rgba(255,255,255,0.042)" : "rgba(15,23,42,0.052)"
                var step = 28
                for (var gx = 14; gx < width; gx += step) {
                    for (var gy = 14; gy < height; gy += step) {
                        ctx.fillRect(gx, gy, 1.25, 1.25)
                    }
                }
            }
        }
    }
}

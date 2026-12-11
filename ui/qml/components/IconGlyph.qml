import QtQuick
import AgentManage

Canvas {
    id: canvas
    property string name: "skills"
    property int size: 16
    property color color: Theme.textPrimary
    property bool filled: false

    width: size
    height: size
    implicitWidth: size
    implicitHeight: size
    antialiasing: true

    onNameChanged: requestPaint()
    onColorChanged: requestPaint()
    onSizeChanged: requestPaint()
    onFilledChanged: requestPaint()

    onPaint: {
        var ctx = getContext("2d")
        ctx.reset()
        var strokeCol = color.toString()
        var tintCol = Qt.rgba(color.r, color.g, color.b, 0.20).toString()
        ctx.strokeStyle = strokeCol
        ctx.fillStyle = strokeCol
        ctx.lineCap = "round"
        ctx.lineJoin = "round"
        var s = width
        var p = s / 24.0
        ctx.lineWidth = Math.max(1.45, 1.75 * p)

        ctx.beginPath()
        if (name === "skills") {
            if (filled) {
                ctx.fillStyle = tintCol
                ctx.beginPath()
                ctx.roundedRect(3.2*p, 3.2*p, 7.6*p, 7.6*p, 2.2*p, 2.2*p)
                ctx.roundedRect(13.2*p, 3.2*p, 7.6*p, 7.6*p, 2.2*p, 2.2*p)
                ctx.roundedRect(3.2*p, 13.2*p, 7.6*p, 7.6*p, 2.2*p, 2.2*p)
                ctx.roundedRect(13.2*p, 13.2*p, 7.6*p, 7.6*p, 2.2*p, 2.2*p)
                ctx.fill()
                ctx.fillStyle = strokeCol
                ctx.beginPath()
            }
            ctx.roundedRect(3.2*p, 3.2*p, 7.6*p, 7.6*p, 2.2*p, 2.2*p)
            ctx.roundedRect(13.2*p, 3.2*p, 7.6*p, 7.6*p, 2.2*p, 2.2*p)
            ctx.roundedRect(3.2*p, 13.2*p, 7.6*p, 7.6*p, 2.2*p, 2.2*p)
            ctx.roundedRect(13.2*p, 13.2*p, 7.6*p, 7.6*p, 2.2*p, 2.2*p)
            ctx.stroke()
        } else if (name === "persona") {
            ctx.arc(12*p, 8*p, 3.8*p, 0, Math.PI * 2)
            if (filled) {
                ctx.fillStyle = tintCol
                ctx.fill()
                ctx.fillStyle = strokeCol
            }
            ctx.stroke()
            ctx.beginPath()
            ctx.moveTo(4.2*p, 19.8*p)
            ctx.quadraticCurveTo(12*p, 13.8*p, 19.8*p, 19.8*p)
            if (filled) {
                ctx.closePath()
                ctx.fillStyle = tintCol
                ctx.fill()
                ctx.fillStyle = strokeCol
                ctx.beginPath()
                ctx.moveTo(4.2*p, 19.8*p)
                ctx.quadraticCurveTo(12*p, 13.8*p, 19.8*p, 19.8*p)
            }
            ctx.stroke()
        } else if (name === "quota") {
            if (filled) {
                ctx.fillStyle = tintCol
                ctx.beginPath()
                ctx.roundedRect(3.2*p, 12.2*p, 3.6*p, 7.8*p, 1.4*p, 1.4*p)
                ctx.roundedRect(10.2*p, 7.2*p, 3.6*p, 12.8*p, 1.4*p, 1.4*p)
                ctx.roundedRect(17.2*p, 4.2*p, 3.6*p, 15.8*p, 1.4*p, 1.4*p)
                ctx.fill()
                ctx.fillStyle = strokeCol
                ctx.beginPath()
            }
            ctx.roundedRect(3.2*p, 12.2*p, 3.6*p, 7.8*p, 1.4*p, 1.4*p)
            ctx.roundedRect(10.2*p, 7.2*p, 3.6*p, 12.8*p, 1.4*p, 1.4*p)
            ctx.roundedRect(17.2*p, 4.2*p, 3.6*p, 15.8*p, 1.4*p, 1.4*p)
            ctx.stroke()
        } else if (name === "rag") {
            if (filled) {
                ctx.fillStyle = tintCol
                ctx.beginPath()
                ctx.ellipse(4.2*p, 3.8*p, 15.6*p, 5.0*p)
                ctx.fill()
                ctx.beginPath()
                ctx.moveTo(4.2*p, 6.3*p)
                ctx.lineTo(4.2*p, 17.5*p)
                ctx.bezierCurveTo(4.2*p, 20.6*p, 19.8*p, 20.6*p, 19.8*p, 17.5*p)
                ctx.lineTo(19.8*p, 6.3*p)
                ctx.closePath()
                ctx.fill()
                ctx.fillStyle = strokeCol
                ctx.beginPath()
            }
            ctx.ellipse(4.2*p, 3.8*p, 15.6*p, 5.0*p)
            ctx.moveTo(4.2*p, 6.3*p); ctx.lineTo(4.2*p, 17.5*p)
            ctx.moveTo(19.8*p, 6.3*p); ctx.lineTo(19.8*p, 17.5*p)
            ctx.stroke()
            ctx.beginPath()
            ctx.moveTo(4.2*p, 11.9*p)
            ctx.bezierCurveTo(4.2*p, 15.0*p, 19.8*p, 15.0*p, 19.8*p, 11.9*p)
            ctx.stroke()
            ctx.beginPath()
            ctx.moveTo(4.2*p, 17.5*p)
            ctx.bezierCurveTo(4.2*p, 20.6*p, 19.8*p, 20.6*p, 19.8*p, 17.5*p)
            ctx.stroke()
        } else if (name === "search") {
            ctx.arc(10.5*p, 10.5*p, 6.2*p, 0, Math.PI * 2)
            ctx.moveTo(15.2*p, 15.2*p); ctx.lineTo(20.5*p, 20.5*p)
            ctx.stroke()
        } else if (name === "refresh") {
            ctx.arc(12*p, 12*p, 7.5*p, 0.35, Math.PI * 1.82)
            ctx.stroke()
            ctx.beginPath()
            ctx.moveTo(16*p, 4*p); ctx.lineTo(19.5*p, 7*p); ctx.lineTo(15.5*p, 9.2*p)
            ctx.stroke()
        } else if (name === "upload") {
            ctx.moveTo(12*p, 15*p); ctx.lineTo(12*p, 4*p)
            ctx.moveTo(7.5*p, 8.5*p); ctx.lineTo(12*p, 4*p); ctx.lineTo(16.5*p, 8.5*p)
            ctx.moveTo(4*p, 16*p); ctx.lineTo(4*p, 20*p); ctx.lineTo(20*p, 20*p); ctx.lineTo(20*p, 16*p)
            ctx.stroke()
        } else if (name === "download") {
            ctx.moveTo(12*p, 4*p); ctx.lineTo(12*p, 15*p)
            ctx.moveTo(7.5*p, 10.5*p); ctx.lineTo(12*p, 15*p); ctx.lineTo(16.5*p, 10.5*p)
            ctx.moveTo(4*p, 16*p); ctx.lineTo(4*p, 20*p); ctx.lineTo(20*p, 20*p); ctx.lineTo(20*p, 16*p)
            ctx.stroke()
        } else if (name === "folder") {
            ctx.moveTo(3*p, 6*p); ctx.lineTo(9.5*p, 6*p); ctx.lineTo(11.5*p, 8.5*p)
            ctx.lineTo(21*p, 8.5*p); ctx.lineTo(21*p, 19*p); ctx.lineTo(3*p, 19*p); ctx.closePath()
            ctx.stroke()
        } else if (name === "zip") {
            ctx.roundedRect(4*p, 3*p, 16*p, 18*p, 2.5*p, 2.5*p)
            ctx.moveTo(12*p, 5*p); ctx.lineTo(12*p, 13*p)
            ctx.moveTo(10*p, 7*p); ctx.lineTo(14*p, 7*p)
            ctx.moveTo(10*p, 10*p); ctx.lineTo(14*p, 10*p)
            ctx.roundedRect(9.5*p, 13*p, 5*p, 4.5*p, 1*p, 1*p)
            ctx.stroke()
        } else if (name === "backup" || name === "history") {
            ctx.arc(12.5*p, 12*p, 7.5*p, -Math.PI*0.75, Math.PI*1.05)
            ctx.stroke()
            ctx.beginPath()
            ctx.moveTo(5*p, 5.5*p); ctx.lineTo(5*p, 10*p); ctx.lineTo(9.5*p, 10*p)
            ctx.moveTo(12.5*p, 8*p); ctx.lineTo(12.5*p, 12.5*p); ctx.lineTo(16*p, 14.5*p)
            ctx.stroke()
        } else if (name === "edit") {
            ctx.moveTo(4*p, 20*p); ctx.lineTo(8.5*p, 19*p); ctx.lineTo(19*p, 8.5*p)
            ctx.lineTo(15.5*p, 5*p); ctx.lineTo(5*p, 15.5*p); ctx.closePath()
            ctx.stroke()
        } else if (name === "copy") {
            ctx.roundedRect(8.5*p, 8.5*p, 11.5*p, 11.5*p, 2*p, 2*p)
            ctx.moveTo(5.5*p, 15.5*p); ctx.lineTo(4*p, 15.5*p); ctx.lineTo(4*p, 4*p); ctx.lineTo(15.5*p, 4*p); ctx.lineTo(15.5*p, 5.5*p)
            ctx.stroke()
        } else if (name === "trash") {
            ctx.moveTo(4*p, 6.5*p); ctx.lineTo(20*p, 6.5*p)
            ctx.moveTo(9*p, 6.5*p); ctx.lineTo(9.8*p, 4*p); ctx.lineTo(14.2*p, 4*p); ctx.lineTo(15*p, 6.5*p)
            ctx.moveTo(6.5*p, 6.5*p); ctx.lineTo(7.5*p, 20*p); ctx.lineTo(16.5*p, 20*p); ctx.lineTo(17.5*p, 6.5*p)
            ctx.stroke()
        } else if (name === "plus") {
            ctx.moveTo(12*p, 5*p); ctx.lineTo(12*p, 19*p)
            ctx.moveTo(5*p, 12*p); ctx.lineTo(19*p, 12*p)
            ctx.stroke()
        } else if (name === "chevronDown") {
            ctx.moveTo(6*p, 9*p); ctx.lineTo(12*p, 15*p); ctx.lineTo(18*p, 9*p)
            ctx.stroke()
        } else if (name === "chevronRight") {
            ctx.moveTo(9*p, 6*p); ctx.lineTo(15*p, 12*p); ctx.lineTo(9*p, 18*p)
            ctx.stroke()
        } else if (name === "sun") {
            ctx.arc(12*p, 12*p, 4.2*p, 0, Math.PI * 2)
            ctx.moveTo(12*p, 2.5*p); ctx.lineTo(12*p, 5*p)
            ctx.moveTo(12*p, 19*p); ctx.lineTo(12*p, 21.5*p)
            ctx.moveTo(2.5*p, 12*p); ctx.lineTo(5*p, 12*p)
            ctx.moveTo(19*p, 12*p); ctx.lineTo(21.5*p, 12*p)
            ctx.moveTo(5.3*p, 5.3*p); ctx.lineTo(7.1*p, 7.1*p)
            ctx.moveTo(16.9*p, 16.9*p); ctx.lineTo(18.7*p, 18.7*p)
            ctx.moveTo(18.7*p, 5.3*p); ctx.lineTo(16.9*p, 7.1*p)
            ctx.moveTo(7.1*p, 16.9*p); ctx.lineTo(5.3*p, 18.7*p)
            ctx.stroke()
        } else if (name === "moon") {
            ctx.arc(13*p, 12*p, 7.5*p, 0.35*Math.PI, 1.75*Math.PI, false)
            ctx.quadraticCurveTo(11*p, 12*p, 17*p, 17.5*p)
            ctx.stroke()
        } else if (name === "sparkle") {
            ctx.moveTo(12*p, 3*p); ctx.lineTo(14*p, 10*p); ctx.lineTo(21*p, 12*p)
            ctx.lineTo(14*p, 14*p); ctx.lineTo(12*p, 21*p); ctx.lineTo(10*p, 14*p)
            ctx.lineTo(3*p, 12*p); ctx.lineTo(10*p, 10*p); ctx.closePath()
            ctx.stroke()
        } else if (name === "warning") {
            ctx.moveTo(12*p, 4*p); ctx.lineTo(21*p, 19.5*p); ctx.lineTo(3*p, 19.5*p); ctx.closePath()
            ctx.moveTo(12*p, 10*p); ctx.lineTo(12*p, 14*p)
            ctx.moveTo(12*p, 17*p); ctx.lineTo(12*p, 17.2*p)
            ctx.stroke()
        } else if (name === "check") {
            ctx.moveTo(5*p, 12.5*p); ctx.lineTo(10*p, 17.5*p); ctx.lineTo(19.5*p, 7*p)
            ctx.stroke()
        } else if (name === "close") {
            ctx.moveTo(6*p, 6*p); ctx.lineTo(18*p, 18*p)
            ctx.moveTo(18*p, 6*p); ctx.lineTo(6*p, 18*p)
            ctx.stroke()
        } else if (name === "sidebar") {
            ctx.roundedRect(3.5*p, 4.5*p, 17*p, 15*p, 2.5*p, 2.5*p)
            ctx.moveTo(9*p, 4.5*p); ctx.lineTo(9*p, 19.5*p)
            ctx.stroke()
        } else if (name === "code") {
            ctx.moveTo(8.5*p, 7*p); ctx.lineTo(3.5*p, 12*p); ctx.lineTo(8.5*p, 17*p)
            ctx.moveTo(15.5*p, 7*p); ctx.lineTo(20.5*p, 12*p); ctx.lineTo(15.5*p, 17*p)
            ctx.moveTo(13.5*p, 5*p); ctx.lineTo(10.5*p, 19*p)
            ctx.stroke()
        } else if (name === "eye") {
            ctx.moveTo(2.5*p, 12*p)
            ctx.quadraticCurveTo(12*p, 4.5*p, 21.5*p, 12*p)
            ctx.quadraticCurveTo(12*p, 19.5*p, 2.5*p, 12*p)
            ctx.stroke()
            ctx.beginPath()
            ctx.arc(12*p, 12*p, 2.6*p, 0, Math.PI * 2)
            ctx.stroke()
        } else if (name === "filter") {
            ctx.moveTo(3.5*p, 5.5*p); ctx.lineTo(20.5*p, 5.5*p)
            ctx.lineTo(14*p, 13*p); ctx.lineTo(14*p, 19*p); ctx.lineTo(10*p, 17*p); ctx.lineTo(10*p, 13*p); ctx.closePath()
            ctx.stroke()
        } else if (name === "terminal") {
            ctx.roundedRect(3.5*p, 4.5*p, 17*p, 15*p, 2.5*p, 2.5*p)
            ctx.moveTo(7.5*p, 9.5*p); ctx.lineTo(11*p, 12.5*p); ctx.lineTo(7.5*p, 15.5*p)
            ctx.moveTo(12.5*p, 15.5*p); ctx.lineTo(16.5*p, 15.5*p)
            ctx.stroke()
        } else if (name === "palette") {
            // Paint palette glyph for Personalization
            ctx.arc(12*p, 12*p, 8.5*p, 0.18*Math.PI, 1.85*Math.PI, false)
            ctx.quadraticCurveTo(15.2*p, 11.5*p, 15.0*p, 14.5*p)
            ctx.quadraticCurveTo(15.0*p, 17.5*p, 19.2*p, 16.5*p)
            ctx.stroke()
            var dots = [[8.2, 9.2], [12.0, 7.2], [15.8, 9.2], [8.5, 14.2]]
            for (var d = 0; d < dots.length; d++) {
                ctx.beginPath()
                ctx.arc(dots[d][0]*p, dots[d][1]*p, 1.25*p, 0, Math.PI * 2)
                ctx.fill()
            }
        } else if (name === "droplet") {
            ctx.moveTo(12*p, 3.2*p)
            ctx.bezierCurveTo(17.5*p, 10.2*p, 19.2*p, 13.8*p, 19.2*p, 15.4*p)
            ctx.arc(12*p, 15.4*p, 7.2*p, 0, Math.PI, false)
            ctx.bezierCurveTo(4.8*p, 13.8*p, 6.5*p, 10.2*p, 12*p, 3.2*p)
            ctx.stroke()
        } else if (name === "windowFrame") {
            ctx.roundedRect(3.5*p, 4.5*p, 17*p, 15*p, 3.2*p, 3.2*p)
            ctx.moveTo(3.5*p, 9.2*p); ctx.lineTo(20.5*p, 9.2*p)
            ctx.stroke()
        } else if (name === "winMin") {
            ctx.moveTo(5.5*p, 12.5*p); ctx.lineTo(18.5*p, 12.5*p)
            ctx.stroke()
        } else if (name === "winMax") {
            ctx.roundedRect(5.5*p, 5.5*p, 13*p, 13*p, 2.2*p, 2.2*p)
            ctx.stroke()
        } else if (name === "winRestore") {
            ctx.roundedRect(5.0*p, 8.2*p, 10.8*p, 10.8*p, 2.0*p, 2.0*p)
            ctx.moveTo(8.5*p, 8.2*p); ctx.lineTo(8.5*p, 6.8*p)
            ctx.quadraticCurveTo(8.5*p, 5.0*p, 10.3*p, 5.0*p)
            ctx.lineTo(17.2*p, 5.0*p)
            ctx.quadraticCurveTo(19.0*p, 5.0*p, 19.0*p, 6.8*p)
            ctx.lineTo(19.0*p, 13.7*p)
            ctx.quadraticCurveTo(19.0*p, 15.5*p, 17.2*p, 15.5*p)
            ctx.lineTo(15.8*p, 15.5*p)
            ctx.stroke()
        }
    }
}

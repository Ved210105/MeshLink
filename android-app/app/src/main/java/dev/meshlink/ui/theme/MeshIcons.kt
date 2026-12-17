package dev.meshlink.ui.theme

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathBuilder
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

/**
 * MeshLink unified 24dp vector icon set (`docs/design-system.md` §6).
 *
 * Uses crisp 1.8dp round-cap, round-join strokes matching the desktop icon language,
 * keeping APK size tiny without pulling in `material-icons-extended`.
 */
object MeshIcons {

    val Home: ImageVector by lazy {
        strokeIcon("MeshHome") {
            moveTo(3.5f, 10.5f)
            lineTo(12f, 3.5f)
            lineTo(20.5f, 10.5f)
            moveTo(5.5f, 9.2f)
            verticalLineTo(19.2f)
            curveTo(5.5f, 19.9f, 6.1f, 20.5f, 6.8f, 20.5f)
            horizontalLineTo(17.2f)
            curveTo(17.9f, 20.5f, 18.5f, 19.9f, 18.5f, 19.2f)
            verticalLineTo(9.2f)
            moveTo(9.8f, 20.5f)
            verticalLineTo(14.5f)
            horizontalLineTo(14.2f)
            verticalLineTo(20.5f)
        }
    }

    val Devices: ImageVector by lazy {
        strokeIcon("MeshDevices") {
            // Laptop
            moveTo(14f, 16f)
            horizontalLineTo(4f)
            curveTo(3.2f, 16f, 2.5f, 15.3f, 2.5f, 14.5f)
            verticalLineTo(6.5f)
            curveTo(2.5f, 5.7f, 3.2f, 5f, 4f, 5f)
            horizontalLineTo(16f)
            curveTo(16.8f, 5f, 17.5f, 5.7f, 17.5f, 6.5f)
            verticalLineTo(8f)
            moveTo(1.5f, 18.5f)
            horizontalLineTo(14f)
            // Phone
            roundedRect(16.2f, 9.5f, 21.8f, 20f, 1.5f)
            moveTo(18.3f, 17.8f)
            horizontalLineTo(19.7f)
        }
    }

    val Network: ImageVector by lazy {
        strokeIcon("MeshNetwork") {
            circle(6f, 7f, 2.2f)
            circle(18f, 7f, 2.2f)
            circle(6f, 17f, 2.2f)
            circle(18f, 17f, 2.2f)
            moveTo(8.2f, 7f); horizontalLineTo(15.8f)
            moveTo(8.2f, 17f); horizontalLineTo(15.8f)
            moveTo(6f, 9.2f); verticalLineTo(14.8f)
            moveTo(18f, 9.2f); verticalLineTo(14.8f)
            moveTo(7.7f, 8.6f); lineTo(16.3f, 15.4f)
        }
    }

    val Activity: ImageVector by lazy {
        strokeIcon("MeshActivity") {
            moveTo(3f, 12f)
            horizontalLineTo(7f)
            lineTo(9.8f, 5.5f)
            lineTo(14.2f, 18.5f)
            lineTo(17f, 12f)
            horizontalLineTo(21f)
        }
    }

    val Bell: ImageVector by lazy {
        strokeIcon("MeshBell") {
            moveTo(6f, 9.8f)
            curveTo(6f, 6.5f, 8.7f, 3.8f, 12f, 3.8f)
            curveTo(15.3f, 3.8f, 18f, 6.5f, 18f, 9.8f)
            verticalLineTo(14.4f)
            lineTo(19.8f, 16.8f)
            horizontalLineTo(4.2f)
            lineTo(6f, 14.4f)
            close()
            moveTo(10f, 19.2f)
            curveTo(10.5f, 20.2f, 11.2f, 20.6f, 12f, 20.6f)
            curveTo(12.8f, 20.6f, 13.5f, 20.2f, 14f, 19.2f)
        }
    }

    val Phone: ImageVector by lazy {
        strokeIcon("MeshPhone") {
            moveTo(6.6f, 4.2f)
            horizontalLineTo(9.4f)
            lineTo(10.8f, 8.2f)
            lineTo(8.7f, 9.8f)
            curveTo(9.8f, 12.2f, 11.8f, 14.2f, 14.2f, 15.3f)
            lineTo(15.8f, 13.2f)
            lineTo(19.8f, 14.6f)
            verticalLineTo(17.4f)
            curveTo(19.8f, 18.7f, 18.7f, 19.8f, 17.4f, 19.8f)
            curveTo(10.1f, 19.3f, 4.7f, 13.9f, 4.2f, 6.6f)
            curveTo(4.2f, 5.3f, 5.3f, 4.2f, 6.6f, 4.2f)
            close()
        }
    }

    val CallEnd: ImageVector by lazy {
        vector("MeshCallEnd") {
            path(fill = SolidColor(Color.Black), pathFillType = PathFillType.NonZero) {
                moveTo(12f, 9f)
                curveTo(10.4f, 9f, 8.85f, 9.25f, 7.4f, 9.72f)
                verticalLineTo(12.82f)
                curveTo(7.4f, 13.21f, 7.17f, 13.56f, 6.84f, 13.72f)
                curveTo(5.86f, 14.21f, 4.97f, 14.84f, 4.17f, 15.57f)
                curveTo(3.8f, 15.92f, 3.12f, 15.91f, 2.76f, 15.56f)
                lineTo(0.29f, 13.08f)
                curveTo(-0.08f, 12.7f, -0.08f, 12.05f, 0.29f, 11.67f)
                curveTo(3.34f, 8.77f, 7.46f, 7f, 12f, 7f)
                curveTo(16.54f, 7f, 20.66f, 8.77f, 23.71f, 11.67f)
                curveTo(24.08f, 12.05f, 24.08f, 12.7f, 23.71f, 13.08f)
                lineTo(21.23f, 15.56f)
                curveTo(20.87f, 15.91f, 20.2f, 15.92f, 19.82f, 15.57f)
                curveTo(19.03f, 14.84f, 18.13f, 14.21f, 17.15f, 13.72f)
                curveTo(16.82f, 13.56f, 16.59f, 13.21f, 16.59f, 12.82f)
                verticalLineTo(9.72f)
                curveTo(15.15f, 9.25f, 13.6f, 9f, 12f, 9f)
                close()
            }
        }
    }

    val Contacts: ImageVector by lazy {
        strokeIcon("MeshContacts") {
            circle(12f, 8.5f, 3.3f)
            moveTo(5.2f, 19.5f)
            curveTo(5.8f, 15.9f, 8.5f, 14f, 12f, 14f)
            curveTo(15.5f, 14f, 18.2f, 15.9f, 18.8f, 19.5f)
        }
    }

    val Message: ImageVector by lazy {
        strokeIcon("MeshMessage") {
            moveTo(5.5f, 4.5f)
            horizontalLineTo(18.5f)
            curveTo(19.6f, 4.5f, 20.5f, 5.4f, 20.5f, 6.5f)
            verticalLineTo(14.5f)
            curveTo(20.5f, 15.6f, 19.6f, 16.5f, 18.5f, 16.5f)
            horizontalLineTo(9.5f)
            lineTo(5f, 20f)
            verticalLineTo(16.5f)
            horizontalLineTo(5.5f)
            curveTo(4.4f, 16.5f, 3.5f, 15.6f, 3.5f, 14.5f)
            verticalLineTo(6.5f)
            curveTo(3.5f, 5.4f, 4.4f, 4.5f, 5.5f, 4.5f)
            close()
        }
    }

    val ScreenShare: ImageVector by lazy {
        strokeIcon("MeshScreenShare") {
            roundedRect(3f, 4.5f, 21f, 16.5f, 2f)
            moveTo(8.5f, 20f); horizontalLineTo(15.5f)
            moveTo(12f, 16.5f); verticalLineTo(20f)
            moveTo(9.5f, 11.2f); lineTo(12f, 8.5f); lineTo(14.5f, 11.2f)
            moveTo(12f, 8.7f); verticalLineTo(13.5f)
        }
    }

    val Folder: ImageVector by lazy {
        strokeIcon("MeshFolder") {
            moveTo(3.5f, 6.8f)
            curveTo(3.5f, 5.8f, 4.3f, 5f, 5.3f, 5f)
            horizontalLineTo(9.4f)
            lineTo(11.4f, 7.2f)
            horizontalLineTo(18.7f)
            curveTo(19.7f, 7.2f, 20.5f, 8f, 20.5f, 9f)
            verticalLineTo(17.2f)
            curveTo(20.5f, 18.2f, 19.7f, 19f, 18.7f, 19f)
            horizontalLineTo(5.3f)
            curveTo(4.3f, 19f, 3.5f, 18.2f, 3.5f, 17.2f)
            close()
        }
    }

    val Clipboard: ImageVector by lazy {
        strokeIcon("MeshClipboard") {
            roundedRect(9f, 3f, 15f, 6.2f, 1.2f)
            moveTo(9f, 4.6f)
            horizontalLineTo(6.5f)
            curveTo(5.4f, 4.6f, 4.5f, 5.5f, 4.5f, 6.6f)
            verticalLineTo(18.8f)
            curveTo(4.5f, 19.9f, 5.4f, 20.8f, 6.5f, 20.8f)
            horizontalLineTo(17.5f)
            curveTo(18.6f, 20.8f, 19.5f, 19.9f, 19.5f, 18.8f)
            verticalLineTo(6.6f)
            curveTo(19.5f, 5.5f, 18.6f, 4.6f, 17.5f, 4.6f)
            horizontalLineTo(15f)
        }
    }

    val Copy: ImageVector by lazy {
        strokeIcon("MeshCopy") {
            roundedRect(8.5f, 8.5f, 19.5f, 20f, 1.8f)
            moveTo(15.5f, 8.5f)
            verticalLineTo(5.8f)
            curveTo(15.5f, 4.8f, 14.7f, 4f, 13.7f, 4f)
            horizontalLineTo(6.3f)
            curveTo(5.3f, 4f, 4.5f, 4.8f, 4.5f, 5.8f)
            verticalLineTo(14.2f)
            curveTo(4.5f, 15.2f, 5.3f, 16f, 6.3f, 16f)
            horizontalLineTo(8.5f)
        }
    }

    val Paste: ImageVector by lazy { Clipboard }

    val Hotspot: ImageVector by lazy {
        strokeIcon("MeshHotspot") {
            moveTo(4.9f, 16.2f)
            curveTo(2.4f, 12.3f, 3.1f, 6.9f, 6.8f, 4.2f)
            moveTo(19.1f, 16.2f)
            curveTo(21.6f, 12.3f, 20.9f, 6.9f, 17.2f, 4.2f)
            moveTo(7.8f, 14.2f)
            curveTo(6.4f, 12.1f, 6.8f, 9.2f, 8.8f, 7.6f)
            moveTo(16.2f, 14.2f)
            curveTo(17.6f, 12.1f, 17.2f, 9.2f, 15.2f, 7.6f)
            circle(12f, 11.2f, 1.6f)
            moveTo(12f, 12.8f)
            verticalLineTo(19.8f)
        }
    }

    val Bluetooth: ImageVector by lazy {
        strokeIcon("MeshBluetooth") {
            moveTo(7f, 7.5f)
            lineTo(16.5f, 16.5f)
            lineTo(12f, 20.5f)
            verticalLineTo(3.5f)
            lineTo(16.5f, 7.5f)
            lineTo(7f, 16.5f)
        }
    }

    val Settings: ImageVector by lazy {
        strokeIcon("MeshSettings") {
            circle(12f, 12f, 3.1f)
            moveTo(12f, 3.2f); verticalLineTo(5.4f)
            moveTo(12f, 18.6f); verticalLineTo(20.8f)
            moveTo(3.2f, 12f); horizontalLineTo(5.4f)
            moveTo(18.6f, 12f); horizontalLineTo(20.8f)
            moveTo(5.8f, 5.8f); lineTo(7.4f, 7.4f)
            moveTo(16.6f, 16.6f); lineTo(18.2f, 18.2f)
            moveTo(18.2f, 5.8f); lineTo(16.6f, 7.4f)
            moveTo(7.4f, 16.6f); lineTo(5.8f, 18.2f)
            circle(12f, 12f, 6.6f)
        }
    }

    val QrCode: ImageVector by lazy {
        strokeIcon("MeshQrCode") {
            roundedRect(3.5f, 3.5f, 10f, 10f, 1.2f)
            roundedRect(14f, 3.5f, 20.5f, 10f, 1.2f)
            roundedRect(3.5f, 14f, 10f, 20.5f, 1.2f)
            moveTo(14f, 14f); horizontalLineTo(16.5f); verticalLineTo(16.5f); horizontalLineTo(14f); close()
            moveTo(18f, 14f); horizontalLineTo(20.5f); verticalLineTo(16.5f)
            moveTo(14f, 18.5f); verticalLineTo(20.5f); horizontalLineTo(17f)
            moveTo(18.5f, 18.5f); horizontalLineTo(20.5f); verticalLineTo(20.5f)
        }
    }

    val Backspace: ImageVector by lazy {
        strokeIcon("MeshBackspace") {
            moveTo(8.5f, 5.5f)
            horizontalLineTo(19.5f)
            curveTo(20.3f, 5.5f, 21f, 6.2f, 21f, 7f)
            verticalLineTo(17f)
            curveTo(21f, 17.8f, 20.3f, 18.5f, 19.5f, 18.5f)
            horizontalLineTo(8.5f)
            lineTo(3.2f, 12f)
            close()
            moveTo(11.5f, 9.5f); lineTo(16.5f, 14.5f)
            moveTo(16.5f, 9.5f); lineTo(11.5f, 14.5f)
        }
    }

    val Plus: ImageVector by lazy {
        strokeIcon("MeshPlus") {
            moveTo(12f, 5f); verticalLineTo(19f)
            moveTo(5f, 12f); horizontalLineTo(19f)
        }
    }

    val Minus: ImageVector by lazy {
        strokeIcon("MeshMinus") {
            moveTo(5f, 12f); horizontalLineTo(19f)
        }
    }

    /** Four rounded tiles of mixed size — the widget board. */
    val Widgets: ImageVector by lazy {
        strokeIcon("MeshWidgets") {
            roundedRect(3.5f, 3.5f, 10.5f, 10.5f, 2f)
            roundedRect(13.5f, 3.5f, 20.5f, 10.5f, 2f)
            roundedRect(3.5f, 13.5f, 20.5f, 20.5f, 2f)
        }
    }

    /** Two four-point stars — motion / delight. */
    val Sparkle: ImageVector by lazy {
        vector("MeshSparkle") {
            path(fill = SolidColor(Color.Black)) {
                moveTo(10f, 3f)
                curveTo(10.6f, 7.4f, 11.6f, 8.4f, 16f, 9f)
                curveTo(11.6f, 9.6f, 10.6f, 10.6f, 10f, 15f)
                curveTo(9.4f, 10.6f, 8.4f, 9.6f, 4f, 9f)
                curveTo(8.4f, 8.4f, 9.4f, 7.4f, 10f, 3f)
                close()
                moveTo(17.5f, 13f)
                curveTo(17.8f, 15.4f, 18.4f, 16f, 20.8f, 16.3f)
                curveTo(18.4f, 16.6f, 17.8f, 17.2f, 17.5f, 19.6f)
                curveTo(17.2f, 17.2f, 16.6f, 16.6f, 14.2f, 16.3f)
                curveTo(16.6f, 16f, 17.2f, 15.4f, 17.5f, 13f)
                close()
            }
        }
    }

    /** Diagonal double arrow — resize. */
    val Resize: ImageVector by lazy {
        strokeIcon("MeshResize") {
            moveTo(14f, 4.5f); horizontalLineTo(19.5f); verticalLineTo(10f)
            moveTo(19.5f, 4.5f); lineTo(4.5f, 19.5f)
            moveTo(4.5f, 14f); verticalLineTo(19.5f); horizontalLineTo(10f)
        }
    }

    val Play: ImageVector by lazy {
        vector("MeshPlay") {
            path(fill = SolidColor(Color.Black)) {
                moveTo(7.5f, 5.2f)
                lineTo(18.8f, 12f)
                lineTo(7.5f, 18.8f)
                close()
            }
        }
    }

    val Pause: ImageVector by lazy {
        vector("MeshPause") {
            path(fill = SolidColor(Color.Black)) {
                moveTo(6.5f, 5f); horizontalLineTo(10.2f); verticalLineTo(19f); horizontalLineTo(6.5f); close()
                moveTo(13.8f, 5f); horizontalLineTo(17.5f); verticalLineTo(19f); horizontalLineTo(13.8f); close()
            }
        }
    }

    val Speaker: ImageVector by lazy {
        strokeIcon("MeshSpeaker") {
            moveTo(4.5f, 9.5f)
            horizontalLineTo(8f)
            lineTo(12.5f, 5.5f)
            verticalLineTo(18.5f)
            lineTo(8f, 14.5f)
            horizontalLineTo(4.5f)
            close()
            moveTo(15.8f, 9.2f)
            curveTo(17.1f, 10.6f, 17.1f, 13.4f, 15.8f, 14.8f)
            moveTo(18.3f, 6.8f)
            curveTo(20.6f, 9.5f, 20.6f, 14.5f, 18.3f, 17.2f)
        }
    }

    val Shield: ImageVector by lazy {
        strokeIcon("MeshShield") {
            moveTo(12f, 3.2f)
            lineTo(19f, 6.2f)
            verticalLineTo(11.6f)
            curveTo(19f, 16.1f, 16f, 19.3f, 12f, 20.8f)
            curveTo(8f, 19.3f, 5f, 16.1f, 5f, 11.6f)
            verticalLineTo(6.2f)
            close()
            moveTo(9.3f, 12.1f)
            lineTo(11.2f, 14f)
            lineTo(15f, 10f)
        }
    }

    val Appearance: ImageVector by lazy {
        strokeIcon("MeshAppearance") {
            circle(12f, 12f, 4.2f)
            moveTo(12f, 3f); verticalLineTo(5f)
            moveTo(12f, 19f); verticalLineTo(21f)
            moveTo(3f, 12f); horizontalLineTo(5f)
            moveTo(19f, 12f); horizontalLineTo(21f)
            moveTo(5.6f, 5.6f); lineTo(7.1f, 7.1f)
            moveTo(16.9f, 16.9f); lineTo(18.4f, 18.4f)
            moveTo(18.4f, 5.6f); lineTo(16.9f, 7.1f)
            moveTo(7.1f, 16.9f); lineTo(5.6f, 18.4f)
        }
    }

    val ChevronRight: ImageVector by lazy {
        strokeIcon("MeshChevronRight") {
            moveTo(9.5f, 6f); lineTo(15.5f, 12f); lineTo(9.5f, 18f)
        }
    }

    val ChevronDown: ImageVector by lazy {
        strokeIcon("MeshChevronDown") {
            moveTo(6f, 9.5f); lineTo(12f, 15.5f); lineTo(18f, 9.5f)
        }
    }

    val ArrowBack: ImageVector by lazy {
        strokeIcon("MeshArrowBack") {
            moveTo(15f, 5.5f); lineTo(8.5f, 12f); lineTo(15f, 18.5f)
        }
    }

    val ArrowUp: ImageVector by lazy {
        strokeIcon("MeshArrowUp") {
            moveTo(12f, 19f); verticalLineTo(5f)
            moveTo(6.8f, 10.2f); lineTo(12f, 5f); lineTo(17.2f, 10.2f)
        }
    }

    val ArrowDown: ImageVector by lazy {
        strokeIcon("MeshArrowDown") {
            moveTo(12f, 5f); verticalLineTo(19f)
            moveTo(6.8f, 13.8f); lineTo(12f, 19f); lineTo(17.2f, 13.8f)
        }
    }

    val Check: ImageVector by lazy {
        strokeIcon("MeshCheck") {
            moveTo(5f, 12.5f); lineTo(9.8f, 17.2f); lineTo(19.2f, 7.2f)
        }
    }

    val Close: ImageVector by lazy {
        strokeIcon("MeshClose") {
            moveTo(6.5f, 6.5f); lineTo(17.5f, 17.5f)
            moveTo(17.5f, 6.5f); lineTo(6.5f, 17.5f)
        }
    }

    val Refresh: ImageVector by lazy {
        strokeIcon("MeshRefresh") {
            moveTo(19.5f, 11.2f)
            curveTo(19.1f, 7.4f, 15.9f, 4.5f, 12f, 4.5f)
            curveTo(8.6f, 4.5f, 5.7f, 6.7f, 4.8f, 9.8f)
            moveTo(19.8f, 6.5f); verticalLineTo(11.3f); horizontalLineTo(15f)
            moveTo(4.5f, 12.8f)
            curveTo(4.9f, 16.6f, 8.1f, 19.5f, 12f, 19.5f)
            curveTo(15.4f, 19.5f, 18.3f, 17.3f, 19.2f, 14.2f)
        }
    }

    val Search: ImageVector by lazy {
        strokeIcon("MeshSearch") {
            circle(10.8f, 10.8f, 6f)
            moveTo(15.3f, 15.3f); lineTo(20f, 20f)
        }
    }

    val Send: ImageVector by lazy {
        strokeIcon("MeshSend") {
            moveTo(20.5f, 4.2f)
            lineTo(3.5f, 11f)
            lineTo(10.2f, 13.8f)
            lineTo(13f, 20.5f)
            close()
            moveTo(10.2f, 13.8f)
            lineTo(20.5f, 4.2f)
        }
    }

    val Trash: ImageVector by lazy {
        strokeIcon("MeshTrash") {
            moveTo(4.5f, 6.8f); horizontalLineTo(19.5f)
            moveTo(9.2f, 6.8f); verticalLineTo(4.8f); horizontalLineTo(14.8f); verticalLineTo(6.8f)
            moveTo(6.5f, 6.8f)
            lineTo(7.4f, 19.2f)
            curveTo(7.5f, 20f, 8.1f, 20.5f, 8.9f, 20.5f)
            horizontalLineTo(15.1f)
            curveTo(15.9f, 20.5f, 16.5f, 20f, 16.6f, 19.2f)
            lineTo(17.5f, 6.8f)
            moveTo(10.2f, 10.5f); verticalLineTo(16.8f)
            moveTo(13.8f, 10.5f); verticalLineTo(16.8f)
        }
    }

    val Laptop: ImageVector by lazy {
        strokeIcon("MeshLaptop") {
            roundedRect(4f, 5.2f, 20f, 16.2f, 1.6f)
            moveTo(2f, 18.8f); horizontalLineTo(22f)
        }
    }

    val Desktop: ImageVector by lazy {
        strokeIcon("MeshDesktop") {
            roundedRect(3f, 4.5f, 21f, 16f, 1.8f)
            moveTo(9f, 20f); horizontalLineTo(15f)
            moveTo(12f, 16f); verticalLineTo(20f)
        }
    }

    val PhoneDevice: ImageVector by lazy {
        strokeIcon("MeshPhoneDevice") {
            roundedRect(6.5f, 3.2f, 17.5f, 20.8f, 2.2f)
            moveTo(10.5f, 18f); horizontalLineTo(13.5f)
        }
    }

    val Tablet: ImageVector by lazy {
        strokeIcon("MeshTablet") {
            roundedRect(4.5f, 3.5f, 19.5f, 20.5f, 2.2f)
            moveTo(10.5f, 18f); horizontalLineTo(13.5f)
        }
    }

    val Text: ImageVector by lazy {
        strokeIcon("MeshText") {
            moveTo(5f, 6f); horizontalLineTo(19f)
            moveTo(12f, 6f); verticalLineTo(19f)
            moveTo(9f, 19f); horizontalLineTo(15f)
        }
    }

    val Image: ImageVector by lazy {
        strokeIcon("MeshImage") {
            roundedRect(3.8f, 4.5f, 20.2f, 19.5f, 2.2f)
            circle(8.8f, 9.2f, 1.5f)
            moveTo(4.2f, 17.2f)
            lineTo(9.5f, 12.4f)
            lineTo(13.2f, 15.8f)
            lineTo(16.2f, 13.2f)
            lineTo(20f, 17f)
        }
    }

    val Eye: ImageVector by lazy {
        strokeIcon("MeshEye") {
            moveTo(2.8f, 12f)
            curveTo(4.8f, 7.6f, 8.1f, 5.5f, 12f, 5.5f)
            curveTo(15.9f, 5.5f, 19.2f, 7.6f, 21.2f, 12f)
            curveTo(19.2f, 16.4f, 15.9f, 18.5f, 12f, 18.5f)
            curveTo(8.1f, 18.5f, 4.8f, 16.4f, 2.8f, 12f)
            close()
            circle(12f, 12f, 2.6f)
        }
    }

    val EyeOff: ImageVector by lazy {
        strokeIcon("MeshEyeOff") {
            moveTo(3.5f, 3.5f); lineTo(20.5f, 20.5f)
            moveTo(9.8f, 5.8f)
            curveTo(10.5f, 5.6f, 11.2f, 5.5f, 12f, 5.5f)
            curveTo(15.9f, 5.5f, 19.2f, 7.6f, 21.2f, 12f)
            curveTo(20.3f, 14f, 19f, 15.6f, 17.4f, 16.8f)
            moveTo(6.6f, 7.2f)
            curveTo(5f, 8.4f, 3.7f, 10f, 2.8f, 12f)
            curveTo(4.8f, 16.4f, 8.1f, 18.5f, 12f, 18.5f)
            curveTo(13.2f, 18.5f, 14.3f, 18.2f, 15.3f, 17.8f)
        }
    }

    val Info: ImageVector by lazy {
        strokeIcon("MeshInfo") {
            circle(12f, 12f, 8.5f)
            moveTo(12f, 11.2f); verticalLineTo(16.2f)
            circle(12f, 8f, 0.5f)
        }
    }

    val Warning: ImageVector by lazy {
        strokeIcon("MeshWarning") {
            moveTo(12f, 4f)
            lineTo(20.8f, 19.2f)
            horizontalLineTo(3.2f)
            close()
            moveTo(12f, 10f); verticalLineTo(14.2f)
            circle(12f, 16.8f, 0.5f)
        }
    }

    val History: ImageVector by lazy { Activity }

    val Mic: ImageVector by lazy {
        strokeIcon("MeshMic") {
            roundedRect(9f, 3.2f, 15f, 13.8f, 3f)
            moveTo(6f, 11f)
            curveTo(6f, 14.4f, 8.7f, 17f, 12f, 17f)
            curveTo(15.3f, 17f, 18f, 14.4f, 18f, 11f)
            moveTo(12f, 17f); verticalLineTo(20.6f)
            moveTo(8.8f, 20.6f); horizontalLineTo(15.2f)
        }
    }

    val MicOff: ImageVector by lazy {
        strokeIcon("MeshMicOff") {
            moveTo(3.5f, 3.5f); lineTo(20.5f, 20.5f)
            moveTo(9f, 9f); verticalLineTo(10.8f)
            curveTo(9f, 12.5f, 10.3f, 13.8f, 12f, 13.8f)
            curveTo(12.6f, 13.8f, 13.2f, 13.6f, 13.7f, 13.2f)
            moveTo(15f, 9.5f); verticalLineTo(6.2f)
            curveTo(15f, 4.5f, 13.7f, 3.2f, 12f, 3.2f)
            curveTo(10.8f, 3.2f, 9.8f, 3.9f, 9.3f, 4.9f)
            moveTo(6f, 11f)
            curveTo(6f, 14.4f, 8.7f, 17f, 12f, 17f)
            curveTo(13.4f, 17f, 14.7f, 16.5f, 15.7f, 15.7f)
            moveTo(12f, 17f); verticalLineTo(20.6f)
            moveTo(8.8f, 20.6f); horizontalLineTo(15.2f)
        }
    }

    fun platformIcon(platform: String): ImageVector = when (platform) {
        "macos" -> Laptop
        "windows", "linux" -> Desktop
        "android_phone" -> PhoneDevice
        "android_tablet" -> Tablet
        else -> Devices
    }

    private fun PathBuilder.circle(cx: Float, cy: Float, r: Float) {
        val k = 0.5522848f * r
        moveTo(cx, cy - r)
        curveTo(cx + k, cy - r, cx + r, cy - k, cx + r, cy)
        curveTo(cx + r, cy + k, cx + k, cy + r, cx, cy + r)
        curveTo(cx - k, cy + r, cx - r, cy + k, cx - r, cy)
        curveTo(cx - r, cy - k, cx - k, cy - r, cx, cy - r)
        close()
    }

    private fun PathBuilder.roundedRect(
        left: Float,
        top: Float,
        right: Float,
        bottom: Float,
        r: Float,
    ) {
        moveTo(left + r, top)
        horizontalLineTo(right - r)
        curveTo(right, top, right, top, right, top + r)
        verticalLineTo(bottom - r)
        curveTo(right, bottom, right, bottom, right - r, bottom)
        horizontalLineTo(left + r)
        curveTo(left, bottom, left, bottom, left, bottom - r)
        verticalLineTo(top + r)
        curveTo(left, top, left, top, left + r, top)
        close()
    }

    private inline fun strokeIcon(
        name: String,
        block: PathBuilder.() -> Unit,
    ): ImageVector = vector(name) {
        path(
            stroke = SolidColor(Color.Black),
            strokeLineWidth = 1.85f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
            pathBuilder = block,
        )
    }

    private inline fun vector(
        name: String,
        block: ImageVector.Builder.() -> Unit,
    ): ImageVector = ImageVector.Builder(
        name = name,
        defaultWidth = 24.dp,
        defaultHeight = 24.dp,
        viewportWidth = 24f,
        viewportHeight = 24f,
    ).apply(block).build()
}

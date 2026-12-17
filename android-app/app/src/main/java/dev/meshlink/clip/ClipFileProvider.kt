package dev.meshlink.clip

import androidx.core.content.FileProvider

/** FileProvider subclass serving cached clipboard images (`authority = "${applicationId}.clip"`). */
class ClipFileProvider : FileProvider()

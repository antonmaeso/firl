package dev.firl.platform.android

import android.content.Context
import dev.firl.platform.AppFolder
import java.io.File

/** The phone's data in the app's private files, in `phone/`. */
class FilesFolder(private val context: Context) : AppFolder {
    override fun path(): String = File(context.filesDir, "phone").apply { mkdirs() }.absolutePath
}

package dev.firl.platform.android

import android.content.Context
import android.content.Intent
import dev.firl.platform.TextSharer

/** [TextSharer] with Android's share sheet: the person picks the app, or nothing happens. */
class AndroidTextSharer(private val context: Context) : TextSharer {
    override fun share(title: String, text: String) {
        val send = Intent(Intent.ACTION_SEND)
            .setType("text/plain")
            .putExtra(Intent.EXTRA_SUBJECT, title)
            .putExtra(Intent.EXTRA_TEXT, text)
        val chooser = Intent.createChooser(send, title).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(chooser)
    }
}

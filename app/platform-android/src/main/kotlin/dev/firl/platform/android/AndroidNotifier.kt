package dev.firl.platform.android

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import dev.firl.platform.Notifier

/**
 * [Notifier] with Android's notifications, one per chat. Where the person
 * hides private content on the lock screen, it only says "New message".
 * Without their permission Android shows nothing.
 */
class AndroidNotifier(private val context: Context) : Notifier {
    private val manager = context.getSystemService(NotificationManager::class.java)

    init {
        val name = context.getString(R.string.messages)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, name, NotificationManager.IMPORTANCE_HIGH))
    }

    override fun show(chatId: String, title: String, text: String) {
        val public = builder().setContentTitle(context.getString(R.string.new_message)).build()
        val shown = builder()
            .setContentTitle(title)
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setPublicVersion(public)
            .setContentIntent(open(chatId))
            .setAutoCancel(true)
            .build()
        manager.notify(chatId, ID, shown)
    }

    override fun clear(chatId: String) = manager.cancel(chatId, ID)

    private fun builder() = Notification.Builder(context, CHANNEL)
        .setSmallIcon(R.drawable.ic_message)
        .setCategory(Notification.CATEGORY_MESSAGE)

    private fun open(chatId: String): PendingIntent? {
        val start = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: return null
        start.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP).putExtra(CHAT, chatId)
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        return PendingIntent.getActivity(context, chatId.hashCode(), start, flags)
    }

    companion object {
        /** The extra of the start intent that names the chat to open. */
        const val CHAT = "chat"
        private const val CHANNEL = "messages"
        private const val ID = 1
    }
}

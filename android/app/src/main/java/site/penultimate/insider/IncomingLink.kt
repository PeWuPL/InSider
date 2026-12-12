package site.penultimate.insider

import android.content.Intent

/**
 * Text that may hold a reel link, taken from an incoming intent: the URI of a VIEW intent
 * or the shared text of a SEND intent. Null for any other intent (e.g. the launcher).
 */
internal fun incomingText(action: String?, dataString: String?, extraText: CharSequence?): String? =
    when (action) {
        Intent.ACTION_VIEW -> dataString
        Intent.ACTION_SEND -> extraText?.toString()
        else -> null
    }?.takeIf { it.isNotBlank() }

internal fun Intent.incomingText(): String? =
    incomingText(action, dataString, getCharSequenceExtra(Intent.EXTRA_TEXT))

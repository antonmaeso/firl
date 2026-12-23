package dev.firl.app

import dev.firl.domain.WordsRecovery

/**
 * The phone's words recovery port (ADR 0069), for the screens to reach through
 * dependency injection. Set when the phone opens; null before that. The node
 * itself stays behind the messenger.
 */
class WordsRecoveryPort {
    @Volatile
    var port: WordsRecovery? = null
}

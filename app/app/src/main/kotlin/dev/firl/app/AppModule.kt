package dev.firl.app

import dev.firl.domain.Announcer
import dev.firl.domain.DebugLog
import dev.firl.domain.Messenger
import dev.firl.domain.OwnProfile
import dev.firl.domain.PhoneSession
import dev.firl.domain.Photo
import dev.firl.feature.chat.ChatViewModel
import dev.firl.feature.chat.ChatsViewModel
import dev.firl.feature.contacts.PeopleViewModel
import dev.firl.feature.contacts.PersonViewModel
import dev.firl.feature.groups.ChatDetailsViewModel
import dev.firl.feature.groups.NewGroupViewModel
import dev.firl.feature.meet.MeetViewModel
import dev.firl.feature.onboarding.SetupViewModel
import dev.firl.feature.onboarding.WelcomeViewModel
import dev.firl.feature.recovery.FriendsViewModel
import dev.firl.feature.recovery.LostPhoneViewModel
import dev.firl.feature.recovery.RecoverViewModel
import dev.firl.feature.recovery.WordsViewModel
import dev.firl.feature.settings.YouViewModel
import dev.firl.platform.AppFolder
import dev.firl.platform.KeyUnlock
import dev.firl.platform.Notifier
import dev.firl.domain.DebugEvent
import dev.firl.platform.PhoneTouch
import dev.firl.platform.TouchLog
import dev.firl.platform.PhotoPicker
import dev.firl.platform.Settings
import dev.firl.platform.TextSharer
import dev.firl.platform.android.AndroidTextSharer
import dev.firl.platform.android.AndroidNotifier
import dev.firl.platform.android.AndroidPhotoPicker
import dev.firl.platform.android.FilesFolder
import dev.firl.platform.android.CarrierTouch
import dev.firl.platform.android.PrefsSettings
import dev.firl.platform.android.UnlockState
import org.koin.android.ext.koin.androidContext
import org.koin.core.module.dsl.viewModel
import org.koin.dsl.module

/** What every variant shares. The variant adds its [dev.firl.domain.PhoneOpener]. */
val appModule = module {
    single<Settings> { PrefsSettings(androidContext()) }
    single<AppFolder> { FilesFolder(androidContext()) }
    // NFC where the phone has it, else Bluetooth held close (ADR 0068); the
    // person may choose Bluetooth on a phone with both (kept in Settings).
    // Its Bluetooth steps go to the debug log: fixed names and numbers only (ADR 0081).
    single<PhoneTouch> {
        val log = get<DebugLog>()
        CarrierTouch(androidContext(), get(), TouchLog { step, number -> log.note(DebugEvent.BLUETOOTH, count = number, detail = step) })
    }
    single<PhotoPicker> { AndroidPhotoPicker() }
    single<Notifier> { AndroidNotifier(androidContext()) }
    // The identity key's unlock window (ADR 0060): MainActivity shows the prompt.
    single { UnlockState() }
    single<KeyUnlock> { get<UnlockState>() }
    // What happened, for the person to share (ADR 0081: no content).
    single { debugLogFor(androidContext()) }
    single<TextSharer> { AndroidTextSharer(androidContext()) }
    // The owner's name and photo go to the phone when it opens (ADR 0065).
    single {
        val settings = get<Settings>()
        PhoneSession({ OwnProfile(settings.ownName, settings.ownPhoto?.let(::Photo)) }, NotedOpener(get(), get<DebugLog>()))
    }
    single { Announcer(get()) }
    // Screens after set-up only: the phone is open by then.
    factory<Messenger> { UnlockingMessenger(get<PhoneSession>().require(), get()) }
    viewModel { SetupViewModel(get(), get()) }
    viewModel { WelcomeViewModel(get(), get<PhoneSession>()::profileChanged) }
    viewModel { WordsViewModel(get()) }
    viewModel { RecoverViewModel(get()) }
    viewModel { FriendsViewModel(get()) }
    viewModel { LostPhoneViewModel(get()) }
    viewModel { ChatsViewModel(get(), { get<Settings>().ownName }) }
    viewModel { PeopleViewModel(get()) }
    viewModel { (id: String) -> PersonViewModel(get(), id) }
    viewModel { YouViewModel(get(), get(), get(), debugLog = get(), sharer = get()) }
    viewModel { MeetViewModel(get(), debug = get()) }
    viewModel { NewGroupViewModel(get()) }
    viewModel { (id: String) -> ChatDetailsViewModel(get(), id) }
    viewModel { params -> ChatViewModel(get(), params.get()) }
}

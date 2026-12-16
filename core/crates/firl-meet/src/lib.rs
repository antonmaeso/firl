//! # firl-meet
//!
//! The meeting handshake (roadmap 2.3, ADR 0045): two people touch phones,
//! the phones run **Noise XX with a key commitment first** over the
//! network, and both screens show the same four emoji before anyone signs.
//!
//! Sans-IO: no network, clock or randomness inside. The caller hands in
//! the time and random bytes, and carries [`Msg`]s between the phones.
//!
//! 1. Each phone makes an [`Offer`]: one-time keys, and a [`Touch`] to give
//!    away, which commits to the one-time Noise key (a hash of it) and says
//!    where to reach the phone.
//! 2. The touch swaps the two `Touch`es. The phone with the smaller
//!    commitment dials ([`role`]): it is the [`Initiator`].
//! 3. `Hello` → `Commit` (the responder's commitment again: other carriers
//!    deliver it only here), then the three Noise XX messages. Each side
//!    checks that the other's one-time key is the one it committed to, so
//!    nobody can pick a key after seeing the other's (a "ground key").
//! 4. Inside Noise each sends its [`Card`]: endpoint cert, device keys,
//!    attestation, and the owner's name and photo ([`Profile`], ADR 0065). The emoji ([`emoji`]) come from both touches and both
//!    one-time keys.
//! 5. After both people confirm, the [`Channel`] carries their MetCert
//!    signatures and the first Olm message ([`Inner`]).

#![deny(missing_docs)]

mod card;
mod channel;
pub mod emoji;
mod handshake;
mod touch;
mod wire;

pub use card::{is_jpeg, Attestation, Card, Profile, MAX_PHOTO, MAX_PROFILE_NAME};
pub use channel::{Channel, Inner};
pub use handshake::{Initiator, Met, Responder};
pub use touch::{role, Offer, Role, Touch};
pub use wire::{from_frame, is_meet_frame, to_frame, Msg, CALLING, MAGIC, MAX_MEET_FRAME};

/// Format version of the touch and of the handshake messages.
pub const MEET_VERSION: u8 = 1;

/// How long a touch can start a handshake, in seconds (by its owner's
/// clock). After that its one-time keys are useless.
pub const TOUCH_LIFETIME_SECS: u64 = 60;

/// How long people have to compare the emoji and confirm, in seconds from
/// the end of the handshake.
pub const CONFIRM_LIFETIME_SECS: u64 = 5 * 60;

/// How far another phone's clock may be off when its touch's time is
/// checked.
pub const CLOCK_SKEW_SECS: u64 = 30;

/// Why a meeting step was refused. Every case ends the meeting: the people
/// touch again. None of them hold keys or emoji.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeetError {
    /// Not a touch or handshake message this build reads.
    Malformed,
    /// A newer (or older) meeting format: update the app.
    Version,
    /// The touch is too old (or its time is far off).
    Expired,
    /// This phone's own touch.
    Own,
    /// The touch was used already, or the message isn't for this meeting.
    NotThisMeeting,
    /// A message out of turn.
    OutOfTurn,
    /// A one-time key isn't the one its touch committed to: someone tried
    /// to choose their key after seeing ours (ADR 0038 point 4).
    GroundKey,
    /// The responder's commitment differs from the one in its touch.
    WrongCommitment,
    /// The Noise handshake failed: tampered with, or someone in the middle.
    Broken,
    /// The other's card doesn't check out (signatures, keys don't match).
    BadCard,
    /// The card names another endpoint than the one talking.
    WrongEndpoint,
    /// No valid key attestation (required in release builds).
    Attestation,
}

impl MeetError {
    /// Why, in a few words for the person (holds no key or emoji).
    pub fn reason(&self) -> &'static str {
        match self {
            MeetError::Malformed => "not a meeting message",
            MeetError::Version => "the other phone needs the same app version",
            MeetError::Expired => "the touch expired: touch again",
            MeetError::Own => "that's this phone's own touch",
            MeetError::NotThisMeeting => "not this meeting: touch again",
            MeetError::OutOfTurn => "meeting messages out of turn",
            MeetError::GroundKey => "the other phone changed its key: possible attack",
            MeetError::WrongCommitment => "the other phone's commitment changed: possible attack",
            MeetError::Broken => "the meeting was tampered with: possible attack",
            MeetError::BadCard => "the other phone's keys don't check out",
            MeetError::WrongEndpoint => "the other phone isn't who it says",
            MeetError::Attestation => "the other phone's key isn't in secure hardware",
        }
    }
}

impl std::fmt::Display for MeetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.reason())
    }
}

impl std::error::Error for MeetError {}

/// Is a time from another phone fresh enough at `now`?
pub(crate) fn fresh_theirs(created_at: u64, now: u64) -> bool {
    created_at <= now.saturating_add(CLOCK_SKEW_SECS)
        && now <= created_at.saturating_add(TOUCH_LIFETIME_SECS + CLOCK_SKEW_SECS)
}

/// Is this phone's own touch from `created_at` still usable at `now`?
pub(crate) fn fresh_mine(created_at: u64, now: u64) -> bool {
    now >= created_at && now - created_at <= TOUCH_LIFETIME_SECS
}

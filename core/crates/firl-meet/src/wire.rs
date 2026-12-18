//! Handshake messages on the wire (ADR 0045, `docs/protocol/meeting.md`).
//!
//! A meeting message travels in one exchange of the `Transport` port, like
//! a packet, but in its own frame: [`MAGIC`] then the postcard-encoded
//! [`Msg`]. Its first byte (`f`, read as a firl frame version, is 102) can
//! never start a firl packet frame, so a receiver tells the two apart
//! before reading anything else. The cert frame of a meeting exchange is
//! [`CALLING`]: the caller is nobody's contact yet.

use crate::touch::Touch;
use firl_protocol::{decode_canonical, encode};
use serde::{Deserialize, Serialize};

/// The first bytes of every meeting frame.
pub const MAGIC: &[u8] = b"firl-meet/1";

/// The cert frame sent before a meeting message.
pub const CALLING: &[u8] = MAGIC;

/// Largest meeting frame read, in bytes: one Noise message (at most 65,535
/// bytes, ADR 0045) and its framing. A card is under 1 KiB, plus an
/// attestation chain (a few KiB, at most 16) and a photo (at most 32 KiB,
/// ADR 0065).
pub const MAX_MEET_FRAME: usize = 66 * 1024;

/// One handshake message.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Msg {
    /// Initiator → responder: "I am this touch, calling about yours".
    Hello {
        /// The initiator's touch.
        touch: Touch,
        /// The commitment of the responder's touch, if a carrier
        /// delivered it (a touch does; Bluetooth won't).
        to: Option<[u8; 32]>,
    },
    /// Responder → initiator: its commitment, before it sees any key.
    Commit {
        /// Hash of the responder's one-time key.
        commitment: [u8; 32],
    },
    /// A Noise XX handshake message (1 and 3 from the initiator, 2 from the
    /// responder).
    Noise {
        /// The responder's commitment: names the meeting.
        session: [u8; 32],
        /// The Noise message.
        bytes: Vec<u8>,
    },
    /// After the handshake: an [`crate::Inner`] sealed by the channel.
    Sealed {
        /// The responder's commitment: names the meeting.
        session: [u8; 32],
        /// Never used twice by one sender.
        nonce: u64,
        /// The ciphertext.
        bytes: Vec<u8>,
    },
    /// The responder read Noise message 3: the emoji are on both screens.
    Shown,
    /// Not answered (not this meeting, out of turn, refused).
    Refused,
}

impl std::fmt::Debug for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Msg::Hello { .. } => "Hello(..)",
            Msg::Commit { .. } => "Commit(..)",
            Msg::Noise { .. } => "Noise(..)",
            Msg::Sealed { .. } => "Sealed(..)",
            Msg::Shown => "Shown",
            Msg::Refused => "Refused",
        })
    }
}

/// Is this a meeting frame (or the cert frame of a meeting exchange)?
pub fn is_meet_frame(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

/// The frame for `msg`.
pub fn to_frame(msg: &Msg) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend(encode(msg));
    out
}

/// Reads a meeting frame: the magic, then a canonical [`Msg`].
pub fn from_frame(bytes: &[u8]) -> Option<Msg> {
    if bytes.len() > MAX_MEET_FRAME {
        return None;
    }
    decode_canonical(bytes.strip_prefix(MAGIC)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use firl_protocol::records::{Packet, PacketFrame};

    #[test]
    fn frames_read_back() {
        for m in [
            Msg::Commit {
                commitment: [7; 32],
            },
            Msg::Noise {
                session: [1; 32],
                bytes: vec![1, 2, 3],
            },
            Msg::Shown,
            Msg::Refused,
        ] {
            assert_eq!(from_frame(&to_frame(&m)), Some(m));
        }
    }

    #[test]
    fn other_frames_are_not_meeting_frames() {
        let packet = firl_protocol::to_frame(&PacketFrame::new(Packet::Ack));
        assert!(!is_meet_frame(&packet));
        assert_eq!(from_frame(&packet), None);
        // ... and a meeting frame is never a packet frame.
        let meet = to_frame(&Msg::Shown);
        assert!(firl_protocol::from_frame::<PacketFrame>(&meet).is_err());
        let mut long = to_frame(&Msg::Noise {
            session: [0; 32],
            bytes: vec![0; MAX_MEET_FRAME],
        });
        assert_eq!(from_frame(&long), None);
        long.truncate(20);
        assert_eq!(from_frame(&long), None);
        let mut trailing = to_frame(&Msg::Shown);
        trailing.push(0);
        assert_eq!(from_frame(&trailing), None);
    }

    #[test]
    fn debug_shows_no_contents() {
        let m = Msg::Noise {
            session: [9; 32],
            bytes: vec![42; 4],
        };
        assert_eq!(format!("{m:?}"), "Noise(..)");
    }
}

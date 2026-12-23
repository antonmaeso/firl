//! Meeting by touch (roadmap 2.3, ADR 0045): the touch swaps two
//! [`firl_meet::Touch`]es, the phones run the handshake of `firl-meet`
//! over the network, both screens show the same emoji, and each owner
//! confirms. Whoever confirms second completes the meeting on both phones.
//!
//! Sans-IO like the rest of [`Node`]: these return frames to send; the
//! [`crate::driver::Driver`] carries them, and hands incoming meeting
//! frames to [`Node::answer_meeting`].
//!
//! The pairwise Olm session is set up inside the meeting: the phone that
//! starts it (the smaller key) sends its Hello in the encrypted channel,
//! so both phones have a session the moment the meeting is done (K40).

use crate::names::met_name;
use crate::node::{Contact, Node, NodeError, Outgoing};
use crate::persist::Changes;
use firl_meet::{
    from_frame, role, to_frame, Attestation, Card, Initiator, Inner, MeetError, Met, Msg, Offer,
    Responder, Role, Touch,
};
use firl_ports::Address;

/// The emoji table and the number shown (ADR 0045).
pub use firl_meet::emoji;
/// How long a touch and a confirmation last.
pub use firl_meet::{CONFIRM_LIFETIME_SECS, TOUCH_LIFETIME_SECS};
/// The largest photo a meeting carries, and the longest name (ADR 0065).
pub use firl_meet::{MAX_PHOTO, MAX_PROFILE_NAME};
use firl_protocol::records::{Direct, MetCert, Packet, WordsPurpose};
use firl_types::{PublicKey, Signature};

/// The attestation a phone asks of the other phone until it is told how to
/// check one ([`Node::set_attestation`]): none in dev builds, and in other
/// builds one nothing passes (PLAN.md 3.4).
pub(crate) fn default_attestation() -> Attestation {
    #[cfg(feature = "dev")]
    {
        Attestation::off()
    }
    #[cfg(not(feature = "dev"))]
    {
        Attestation::required()
    }
}

/// Where a meeting is.
pub(crate) enum Meeting {
    /// A touch was given; maybe the other's was received.
    Offered {
        offer: Box<Offer>,
        theirs: Option<Touch>,
    },
    /// This phone dials.
    Initiating(Box<Initiator>),
    /// This phone waits for (or runs) the other's handshake.
    Responding(Box<Responder>),
    /// The handshake is done: emoji on the screen.
    Shown(Box<Shown>),
}

/// After the handshake.
/// How long the words step may run after both have confirmed (ADR 0069): a
/// friend has this long to pick whom it helps and unlock.
pub const WORDS_WINDOW_SECS: u64 = 5 * 60;

pub(crate) struct Shown {
    met: Met,
    id: u64,
    since: u64,
    mine: Option<Signature>,
    theirs: Option<Signature>,
    /// An Olm message from them, for once they're a contact.
    olm: Option<Direct>,
    /// The Hello this phone sent in the meeting: its outbox number.
    hello: Option<u64>,
    state: MeetingState,
    /// When both had confirmed (the words step's window starts then).
    met_at: Option<u64>,
}

/// How far the meeting on the screen is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeetingState {
    /// Both screens show the emoji: compare, then confirm or cancel.
    Comparing,
    /// This phone's owner confirmed; the other hasn't yet.
    WaitingForThem,
    /// Both confirmed: they're a contact.
    Met,
    /// One of them said "not them" (or it went wrong after the emoji).
    Cancelled,
    /// Nobody confirmed in time.
    Expired,
}

/// The meeting to show.
#[derive(Clone, PartialEq, Eq)]
pub struct MeetingView {
    /// Changes with every handshake (to tell meetings apart).
    pub id: u64,
    /// The other phone's identity key.
    pub who: PublicKey,
    /// The name they'd get (or have) on this phone: the one chosen here, or
    /// the one they sent (ADR 0065), or one from their key.
    pub name: String,
    /// The photo they sent (a JPEG checked only for its size and first and
    /// last bytes); empty if none.
    pub photo: Vec<u8>,
    /// Indices into [`firl_meet::emoji::TABLE`].
    pub emoji: [u8; firl_meet::emoji::COUNT],
    /// How far it is.
    pub state: MeetingState,
}

// The emoji are for the screen only.
impl std::fmt::Debug for MeetingView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MeetingView({}, {:?})", self.id, self.state)
    }
}

/// What to do after a meeting step.
#[derive(Debug)]
pub enum MeetStep {
    /// Send this frame to the same phone, and hand its answer back.
    Send(Vec<u8>),
    /// The emoji are on both screens.
    Shown,
    /// Confirmed here; waiting for the other person.
    Waiting,
    /// Both confirmed: the new contact.
    Met(Box<Contact>),
    /// The other person cancelled.
    Cancelled,
}

/// A frame answering a request, and the pairwise messages it queued.
type Answer = (Vec<u8>, Outgoing);

fn failed(e: MeetError) -> NodeError {
    NodeError::Meet(e.reason())
}

fn address(touch: &Touch) -> Address {
    Address {
        endpoint: touch.endpoint,
        relay: touch.relay.clone(),
    }
}

impl Shown {
    fn pending(&self, now: u64) -> bool {
        matches!(
            self.state,
            MeetingState::Comparing | MeetingState::WaitingForThem
        ) && !self.expired(now)
    }

    fn expired(&self, now: u64) -> bool {
        now > self.since.saturating_add(CONFIRM_LIFETIME_SECS)
    }
}

impl Node {
    fn card(&self) -> Result<Card, NodeError> {
        Ok(Card {
            cert: self
                .endpoint
                .clone()
                .ok_or(NodeError::Meet("no endpoint yet"))?,
            device_keys: self.device_keys.clone(),
            attestation: self.identity.attestation().to_vec(),
            profile: self.profile.clone(),
        })
    }

    /// How the other phone's key attestation is checked from now on
    /// (ADR 0060): `firl_attest` under this phone's policy in release
    /// builds. Dev builds may keep the default, which accepts any card.
    pub fn set_attestation(&mut self, check: Attestation) {
        self.attestation = check;
    }

    fn shown(&self) -> Option<&Shown> {
        match &self.touch_meeting {
            Some(Meeting::Shown(s)) => Some(s),
            _ => None,
        }
    }

    /// What this phone gives in a touch: a fresh one each time, replacing
    /// a meeting that hasn't reached the emoji. While emoji are being
    /// compared, a touch is refused: the person on the screen can't change
    /// under its owner's finger (ADR 0037).
    pub fn touch_offer(&mut self, now: u64) -> Result<Vec<u8>, NodeError> {
        if self.shown().is_some_and(|s| s.pending(now)) {
            return Err(NodeError::Meet("a meeting is under way"));
        }
        let endpoint = self
            .endpoint
            .as_ref()
            .ok_or(NodeError::Meet("no endpoint yet"))?;
        let offer = Offer::new(
            endpoint.endpoint,
            endpoint.relay.clone(),
            now,
            crate::identity::random_bytes(),
        );
        let bytes = offer.touch().to_bytes();
        self.touch_meeting = Some(Meeting::Offered {
            offer: Box::new(offer),
            theirs: None,
        });
        Ok(bytes)
    }

    /// The touch gave the other phone's touch. If this phone dials, returns
    /// where and the first frame to send (hand the answers to
    /// [`Node::meeting_reply`]); otherwise the other phone dials.
    pub fn touched(
        &mut self,
        theirs: &[u8],
        now: u64,
    ) -> Result<Option<(Address, Vec<u8>)>, NodeError> {
        let touch = Touch::from_bytes(theirs).map_err(failed)?;
        match self.touch_meeting.take() {
            Some(Meeting::Offered {
                offer,
                theirs: None,
            }) => match role(offer.touch(), &touch).map_err(failed)? {
                Role::Initiator => {
                    let to = address(&touch);
                    let (init, hello) = Initiator::start(*offer, touch, now).map_err(failed)?;
                    self.touch_meeting = Some(Meeting::Initiating(Box::new(init)));
                    Ok(Some((to, to_frame(&hello))))
                }
                Role::Responder => {
                    self.touch_meeting = Some(Meeting::Offered {
                        offer,
                        theirs: Some(touch),
                    });
                    Ok(None)
                }
            },
            // Their Hello came before their touch was handed over: fine.
            Some(Meeting::Responding(r)) => {
                self.touch_meeting = Some(Meeting::Responding(r));
                Ok(None)
            }
            // ... or their whole handshake did.
            Some(Meeting::Shown(s)) if s.met.their_touch == touch => {
                self.touch_meeting = Some(Meeting::Shown(s));
                Ok(None)
            }
            other => {
                self.touch_meeting = other;
                Err(NodeError::Meet("touch again"))
            }
        }
    }

    /// Which handshake is shown and how far it is (expiry left out).
    pub(crate) fn meeting_status(&self) -> Option<(u64, MeetingState)> {
        self.shown().map(|s| (s.id, s.state))
    }

    /// The meeting on the screen, if any.
    pub fn meeting(&self, now: u64) -> Option<MeetingView> {
        let s = self.shown()?;
        let who = s.met.their_key;
        let state = match s.state {
            MeetingState::Comparing | MeetingState::WaitingForThem if s.expired(now) => {
                MeetingState::Expired
            }
            other => other,
        };
        Some(MeetingView {
            id: s.id,
            who,
            name: met_name(self.name_of(who), &who, &s.met.card.profile),
            photo: s.met.card.profile.photo.clone(),
            emoji: s.met.emoji,
            state,
        })
    }

    fn show(&mut self, met: Met, now: u64) {
        self.meetings += 1;
        self.touch_meeting = Some(Meeting::Shown(Box::new(Shown {
            met,
            id: self.meetings,
            since: now,
            mine: None,
            theirs: None,
            olm: None,
            hello: None,
            state: MeetingState::Comparing,
            met_at: None,
        })));
    }

    /// The answer to a frame this phone sent: the next step.
    pub fn meeting_reply(&mut self, answer: &[u8], now: u64) -> Result<MeetStep, NodeError> {
        let msg = from_frame(answer).ok_or(NodeError::Meet("not a meeting answer"))?;
        if msg == Msg::Refused {
            if let Some(Meeting::Initiating(_)) = self.touch_meeting {
                self.touch_meeting = None;
            }
            return Err(NodeError::Meet("the other phone refused: touch again"));
        }
        match self.touch_meeting.take() {
            Some(Meeting::Initiating(mut init)) => {
                let step = match msg {
                    Msg::Commit { .. } => init
                        .on_commit(&msg, now)
                        .map(|m| MeetStep::Send(to_frame(&m))),
                    _ => {
                        let card = self.card()?;
                        match init.on_noise2(&msg, &card, self.attestation.clone()) {
                            Ok((m3, met)) => {
                                self.show(met, now);
                                return Ok(MeetStep::Send(to_frame(&m3)));
                            }
                            Err(e) => Err(e),
                        }
                    }
                };
                let step = step.map_err(failed)?;
                self.touch_meeting = Some(Meeting::Initiating(init));
                Ok(step)
            }
            Some(Meeting::Shown(mut s)) => {
                let step = match msg {
                    Msg::Shown => Ok(MeetStep::Shown),
                    sealed => match s.met.channel.open(&sealed) {
                        Ok(inner) => {
                            let answered = s.hello.take();
                            let peer = s.met.their_key;
                            self.touch_meeting = Some(Meeting::Shown(s));
                            // Their answer came: the Hello in it arrived.
                            if let Some(n) = answered {
                                self.delivered(peer, &[n])?;
                            }
                            return self.on_inner(inner, now).map(|(step, _)| step);
                        }
                        Err(e) => Err(failed(e)),
                    },
                };
                self.touch_meeting = Some(Meeting::Shown(s));
                step
            }
            other => {
                self.touch_meeting = other;
                Err(NodeError::Meet("no meeting under way"))
            }
        }
    }

    /// A meeting frame from the endpoint `caller` (as the connection
    /// authenticated it). Always answers, `Refused` when it isn't for the
    /// meeting under way. `Outgoing`: pairwise messages queued.
    pub fn answer_meeting(
        &mut self,
        caller: [u8; 32],
        request: &[u8],
        now: u64,
    ) -> (Vec<u8>, Outgoing) {
        let refused = || (to_frame(&Msg::Refused), Outgoing::default());
        let Some(msg) = from_frame(request) else {
            return refused();
        };
        match self.touch_meeting.take() {
            // The first Hello for this touch makes this phone the responder;
            // any other leaves the offer as it was.
            Some(Meeting::Offered { offer, theirs }) => {
                let mut r = Responder::new(*offer, theirs);
                match r.on_hello(&msg, &caller, now) {
                    Ok(commit) => {
                        self.touch_meeting = Some(Meeting::Responding(Box::new(r)));
                        (to_frame(&commit), Outgoing::default())
                    }
                    Err(_) => {
                        if let Some((offer, theirs)) = r.into_offer() {
                            self.touch_meeting = Some(Meeting::Offered {
                                offer: Box::new(offer),
                                theirs,
                            });
                        }
                        refused()
                    }
                }
            }
            Some(Meeting::Responding(mut r)) => {
                let answer = match &msg {
                    Msg::Noise { .. } if r.caller() == Some(caller) => match self.card() {
                        Ok(card) => match r.on_noise1(&msg, &card, now) {
                            Err(MeetError::OutOfTurn) => {
                                match r.on_noise3(&msg, self.attestation.clone()) {
                                    Ok((shown, met)) => {
                                        self.show(met, now);
                                        return (to_frame(&shown), Outgoing::default());
                                    }
                                    Err(e) => Err(e),
                                }
                            }
                            other => other,
                        },
                        Err(_) => Err(MeetError::Broken),
                    },
                    _ => Err(MeetError::NotThisMeeting),
                };
                // A stranger's message doesn't end the meeting; a failed
                // handshake does (the responder refuses everything after).
                self.touch_meeting = Some(Meeting::Responding(r));
                match answer {
                    Ok(m) => (to_frame(&m), Outgoing::default()),
                    Err(_) => refused(),
                }
            }
            Some(Meeting::Shown(mut s)) => {
                if s.met.their_touch.endpoint != caller {
                    self.touch_meeting = Some(Meeting::Shown(s));
                    return refused();
                }
                let inner = s.met.channel.open(&msg);
                self.touch_meeting = Some(Meeting::Shown(s));
                let Ok(inner) = inner else {
                    return refused();
                };
                match self.on_inner(inner, now) {
                    Ok((_, Some((reply, out)))) => (reply, out),
                    _ => refused(),
                }
            }
            other => {
                self.touch_meeting = other;
                refused()
            }
        }
    }

    /// Something the other phone said on the channel. Returns the step for
    /// a reply this phone waited for, and the answer for a request.
    fn on_inner(
        &mut self,
        inner: Inner,
        now: u64,
    ) -> Result<(MeetStep, Option<Answer>), NodeError> {
        let Some(Meeting::Shown(s)) = self.touch_meeting.as_mut() else {
            return Err(NodeError::Meet("no meeting under way"));
        };
        match inner {
            Inner::Confirm { sig, olm } => {
                if s.state == MeetingState::Cancelled
                    || (s.expired(now) && s.state != MeetingState::Met)
                {
                    return Err(NodeError::Meet("the meeting ended"));
                }
                s.theirs = Some(sig);
                if olm.is_some() {
                    s.olm = olm;
                }
                let mut out = Outgoing::default();
                let mut step = MeetStep::Waiting;
                let mut hello = None;
                if s.mine.is_some() {
                    // Sent in an answer: whether it arrives isn't known, so
                    // the outbox keeps its copy.
                    let (contact, h) = self.finish(now, &mut out)?;
                    hello = h.map(|(_, d)| d);
                    step = MeetStep::Met(Box::new(contact));
                }
                let Some(Meeting::Shown(s)) = self.touch_meeting.as_mut() else {
                    return Err(NodeError::Meet("no meeting under way"));
                };
                let reply = match s.mine {
                    Some(sig) => Inner::Confirm { sig, olm: hello },
                    None => Inner::Waiting,
                };
                let frame = to_frame(&s.met.channel.seal(&reply));
                Ok((step, Some((frame, out))))
            }
            Inner::Waiting => Ok((MeetStep::Waiting, None)),
            Inner::Cancel => {
                if s.state != MeetingState::Met {
                    s.state = MeetingState::Cancelled;
                }
                let frame = to_frame(&s.met.channel.seal(&Inner::Ack));
                Ok((MeetStep::Cancelled, Some((frame, Outgoing::default()))))
            }
            Inner::Ack => Ok((MeetStep::Waiting, None)),
            Inner::Words(bytes) => self.on_words(bytes, now),
        }
    }

    /// The words step's window: the meeting must be confirmed by both and
    /// within [`WORDS_WINDOW_SECS`] of that. Past it, the meeting's keys are
    /// dropped. Returns the other phone's key.
    fn words_window(&mut self, now: u64) -> Result<PublicKey, NodeError> {
        let Some(Meeting::Shown(s)) = self.touch_meeting.as_ref() else {
            return Err(NodeError::Meet("no meeting under way"));
        };
        if s.state != MeetingState::Met {
            return Err(NodeError::Meet("the meeting isn't confirmed by both"));
        }
        let peer = s.met.their_key;
        let open = s
            .met_at
            .is_some_and(|t| now <= t.saturating_add(WORDS_WINDOW_SECS));
        if !open {
            self.touch_meeting = None;
            return Err(NodeError::Meet("the words step's time is up"));
        }
        Ok(peer)
    }

    /// The other phone of a confirmed meeting whose words step is open.
    pub fn words_meeting_peer(&self, now: u64) -> Option<PublicKey> {
        let Some(Meeting::Shown(s)) = self.touch_meeting.as_ref() else {
            return None;
        };
        let open = s.state == MeetingState::Met
            && s.met_at
                .is_some_and(|t| now <= t.saturating_add(WORDS_WINDOW_SECS));
        open.then_some(s.met.their_key)
    }

    /// New phone: the frame carrying a words request to the other phone of
    /// the confirmed meeting. Returns the other phone's key, its address and
    /// the frame to send.
    pub(crate) fn words_meeting_frame(
        &mut self,
        packet: &Packet,
        now: u64,
    ) -> Result<(PublicKey, Address, Vec<u8>), NodeError> {
        let peer = self.words_window(now)?;
        let bytes = firl_protocol::encode(packet);
        let Some(Meeting::Shown(s)) = self.touch_meeting.as_mut() else {
            return Err(NodeError::Meet("no meeting under way"));
        };
        let frame = to_frame(&s.met.channel.seal(&Inner::Words(bytes)));
        Ok((peer, address(&s.met.their_touch), frame))
    }

    /// New phone: the other phone's answer (a frame) to a words request.
    pub(crate) fn words_meeting_reply(
        &mut self,
        frame: &[u8],
        now: u64,
    ) -> Result<Packet, NodeError> {
        self.words_window(now)?;
        let Some(msg) = from_frame(frame) else {
            return Err(NodeError::Meet("the other phone didn't answer"));
        };
        let Some(Meeting::Shown(s)) = self.touch_meeting.as_mut() else {
            return Err(NodeError::Meet("no meeting under way"));
        };
        let Ok(Inner::Words(bytes)) = s.met.channel.open(&msg) else {
            return Err(NodeError::Meet("the other phone's answer doesn't open"));
        };
        firl_protocol::decode_canonical(&bytes)
            .map_err(|_| NodeError::Meet("the other phone's answer is malformed"))
    }

    /// Friend side: a words request on the confirmed meeting. Only the two
    /// recovery asks are answered (the hold step and the blinded ask); any
    /// other words request is refused. The answer goes back on the channel.
    fn on_words(
        &mut self,
        bytes: Vec<u8>,
        now: u64,
    ) -> Result<(MeetStep, Option<Answer>), NodeError> {
        let peer = self.words_window(now)?;
        let packet: Packet = firl_protocol::decode_canonical(&bytes)
            .map_err(|_| NodeError::Meet("the words request is malformed"))?;
        let answer = match packet {
            Packet::WordsHoldAsk { salt } => self.words_on_hold_ask(peer, salt, now),
            Packet::WordsAsk {
                purpose: WordsPurpose::Recover,
                owner,
                kind,
                point,
                salt,
            } => self.words_on_ask(peer, WordsPurpose::Recover, owner, kind, point, salt, now)?,
            Packet::WordsKeyAsk {
                purpose: WordsPurpose::Recover,
                owner,
                salt,
            } => self.words_on_key_ask(peer, WordsPurpose::Recover, owner, &salt, now),
            _ => Packet::Refused,
        };
        let reply = firl_protocol::encode(&answer);
        let Some(Meeting::Shown(s)) = self.touch_meeting.as_mut() else {
            return Err(NodeError::Meet("no meeting under way"));
        };
        let frame = to_frame(&s.met.channel.seal(&Inner::Words(reply)));
        Ok((MeetStep::Waiting, Some((frame, Outgoing::default()))))
    }

    /// Ends the words step: the meeting's keys are dropped (ADR 0069).
    pub fn words_meeting_end(&mut self) {
        if let Some(Meeting::Shown(s)) = self.touch_meeting.as_ref() {
            if s.state == MeetingState::Met {
                self.touch_meeting = None;
            }
        }
    }

    /// Both signatures are here: store the contact (once), take their Olm
    /// message, and return the Hello this phone starts the session with.
    fn finish(
        &mut self,
        now: u64,
        out: &mut Outgoing,
    ) -> Result<(Contact, Option<(u64, Direct)>), NodeError> {
        let me = self.id();
        let Some(Meeting::Shown(s)) = self.touch_meeting.as_mut() else {
            return Err(NodeError::Meet("no meeting under way"));
        };
        let peer = s.met.their_key;
        let mut c = Changes::default();
        if s.state == MeetingState::Met {
            // Already done: only an Olm message may be new.
            let olm = s.olm.take();
            if let Some(d) = olm {
                self.take_direct(peer, &d, now, &mut c, out);
                c.sessions = true;
                self.commit(c)?;
            }
            let contact = self
                .contacts
                .get(&peer)
                .cloned()
                .ok_or(NodeError::NotAContact)?;
            return Ok((contact, None));
        }
        let (Some(mine), Some(theirs)) = (s.mine, s.theirs) else {
            return Err(NodeError::Meet("both must confirm"));
        };
        if s.expired(now) || s.state == MeetingState::Cancelled {
            return Err(NodeError::Meet("the meeting ended"));
        }
        let body = s.met.cert_body(me);
        let (sig_a, sig_b) = if body.a == me {
            (mine, theirs)
        } else {
            (theirs, mine)
        };
        let met = MetCert { body, sig_a, sig_b };
        if !met.verify() {
            s.state = MeetingState::Cancelled;
            return Err(NodeError::Meet("their signature doesn't match"));
        }
        if self
            .removed
            .get(&peer)
            .is_some_and(|r| r.unfriend.revokes(&met))
        {
            return Err(NodeError::Meet("removed since: touch again"));
        }
        let card = s.met.card.clone();
        let olm = s.olm.take();
        let contact = Contact {
            name: met_name(self.name_of(peer), &peer, &card.profile),
            cert: met,
            keys: card.device_keys.clone(),
            endpoint: Some(card.cert.clone()),
        };
        self.crypto
            .add_peer(contact.keys.clone())
            .map_err(|_| NodeError::Meet("their encryption keys don't check out"))?;
        self.contacts.insert(peer, contact.clone());
        self.removed.remove(&peer);
        c.contacts.insert(peer);
        // Their photo as they sent it now: a new one, or none any more.
        match card.profile.photo {
            p if p.is_empty() => self.photos.remove(&peer),
            p => self.photos.insert(peer, p),
        };
        c.photos.insert(peer);
        // The touch card doesn't carry how to find this phone's owner if
        // they lose it (ADR 0047): handed over next, until it arrives.
        if self.my_recovery.is_some() {
            self.cert_owed.insert(peer);
            c.cert_owed = true;
        }
        c.sessions = true;
        let hello = self.pair(peer, &mut c, out);
        if let Some(d) = olm {
            self.take_direct(peer, &d, now, &mut c, out);
        }
        self.commit(c)?;
        if let Some(Meeting::Shown(s)) = self.touch_meeting.as_mut() {
            s.state = MeetingState::Met;
            s.met_at = Some(now);
        }
        Ok((contact, hello))
    }

    /// The owner confirmed it's them: signs the MetCert body. Returns where
    /// to send the frame (hand the answer to [`Node::meeting_reply`]), and
    /// the contact if this completed the meeting.
    #[allow(clippy::type_complexity)]
    pub fn confirm_meeting(
        &mut self,
        now: u64,
    ) -> Result<(Address, Vec<u8>, Option<Contact>, Outgoing), NodeError> {
        let me = self.id();
        let Some(Meeting::Shown(s)) = self.touch_meeting.as_mut() else {
            return Err(NodeError::Meet("no meeting to confirm"));
        };
        if s.state == MeetingState::Cancelled {
            return Err(NodeError::Meet("the other person cancelled"));
        }
        if s.state != MeetingState::Met && s.expired(now) {
            return Err(NodeError::Meet("time ran out: touch again"));
        }
        if s.mine.is_none() {
            let body = s.met.cert_body(me);
            let sig = self.identity.sign(&body.signing_bytes()).map_err(|e| {
                NodeError::Meet(match e {
                    // The hardware key's unlock window ran out (ADR
                    // 0060): unlock, then confirm again.
                    firl_ports::SignError::NeedsAuth => "unlock the phone, then confirm again",
                    _ => "the device key didn't sign",
                })
            })?;
            let Some(Meeting::Shown(s)) = self.touch_meeting.as_mut() else {
                return Err(NodeError::Meet("no meeting to confirm"));
            };
            s.mine = Some(sig);
            s.state = MeetingState::WaitingForThem;
        }
        let mut out = Outgoing::default();
        let mut done = None;
        let mut hello = None;
        let ready = self.shown().is_some_and(|s| s.theirs.is_some());
        if ready {
            let (contact, h) = self.finish(now, &mut out)?;
            done = Some(contact);
            hello = h;
        }
        let Some(Meeting::Shown(s)) = self.touch_meeting.as_mut() else {
            return Err(NodeError::Meet("no meeting to confirm"));
        };
        // Its answer will show the Hello arrived (see `meeting_reply`).
        if let Some((n, _)) = &hello {
            s.hello = Some(*n);
        }
        let hello = hello.map(|(_, d)| d);
        let sig = s.mine.expect("signed above");
        let frame = to_frame(&s.met.channel.seal(&Inner::Confirm { sig, olm: hello }));
        Ok((address(&s.met.their_touch), frame, done, out))
    }

    /// The owner said "not them" (or left the screen). Returns the frame
    /// telling the other phone, if the emoji were shown.
    pub fn cancel_meeting(&mut self) -> Option<(Address, Vec<u8>)> {
        match self.touch_meeting.take() {
            Some(Meeting::Shown(mut s)) if s.state != MeetingState::Met => {
                s.state = MeetingState::Cancelled;
                let frame = to_frame(&s.met.channel.seal(&Inner::Cancel));
                let to = address(&s.met.their_touch);
                self.touch_meeting = Some(Meeting::Shown(s));
                Some((to, frame))
            }
            Some(Meeting::Shown(s)) => {
                self.touch_meeting = Some(Meeting::Shown(s));
                None
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    /// 🔒 A build without `dev` refuses every card until it is told how to
    /// check attestations (the hardware-key phone does, ADR 0060).
    #[cfg(not(feature = "dev"))]
    #[test]
    fn a_release_build_requires_attestation() {
        let key = firl_types::PublicKey([2; 33]);
        assert!(!super::default_attestation().check(&key, &[]));
    }

    /// Dev builds go without (emulators, software keys).
    #[cfg(feature = "dev")]
    #[test]
    fn a_dev_build_goes_without_attestation() {
        let key = firl_types::PublicKey([2; 33]);
        assert!(super::default_attestation().check(&key, &[]));
    }
}

//! What this phone calls people, and the owner's own name and photo.
//!
//! At a meeting each phone sends its owner's name and photo (ADR 0065). A
//! new contact gets the name they sent; a name chosen here always wins and
//! is never sent anywhere. Their photo is the one from their last meeting.

use crate::node::{Node, NodeError};
use crate::persist::Changes;
use firl_meet::Profile;
use firl_protocol::records::GroupId;
use firl_types::PublicKey;

/// The longest name kept, in characters.
pub const MAX_NAME_CHARS: usize = 40;

/// The first bytes of a key, in hex, for display.
pub fn short(k: &PublicKey) -> String {
    k.as_bytes()[1..5]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// What someone is called until they're given a name.
pub fn first_name(key: &PublicKey) -> String {
    format!("contact-{}", short(key))
}

/// `name` as it's kept: one line, no invisible characters that could make
/// it read differently than it is, at most [`MAX_NAME_CHARS`].
pub(crate) fn clean(name: &str) -> String {
    let hidden = |c: char| matches!(c, '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}');
    let visible: String = name
        .chars()
        .filter(|c| !hidden(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<&str> = visible.split_whitespace().collect();
    let cut: String = words.join(" ").chars().take(MAX_NAME_CHARS).collect();
    cut.trim_end().to_string()
}

/// The name `who` gets at a meeting where they sent `theirs`: the one this
/// phone already calls them, unless that is still the one from their key;
/// else the name they sent, cleaned; else the one from their key.
pub(crate) fn met_name(known: Option<&str>, who: &PublicKey, theirs: &Profile) -> String {
    let default = first_name(who);
    match known {
        Some(n) if n != default => n.to_string(),
        _ => match clean(&theirs.name) {
            n if n.is_empty() => default,
            n => n,
        },
    }
}

impl Node {
    /// The owner's name and photo, sent to the other phone at each meeting
    /// from now on (ADR 0065). The name is cleaned like a contact's; blank
    /// sends none. `photo` is a JPEG of at most [`firl_meet::MAX_PHOTO`]
    /// bytes, or empty. Kept in memory only: set it each time the phone
    /// opens. Errors: `Meet` (the photo is too large or not a JPEG).
    pub fn set_profile(&mut self, name: &str, photo: Vec<u8>) -> Result<(), NodeError> {
        let profile = Profile {
            name: clean(name),
            photo,
        };
        if !profile.is_valid() {
            return Err(NodeError::Meet(
                "the photo must be a JPEG of at most 32 KiB",
            ));
        }
        self.profile = profile;
        Ok(())
    }

    /// The photo `who` sent at their last meeting (a JPEG), contacts and
    /// removed ones alike; none if they sent none.
    pub fn photo_of(&self, who: PublicKey) -> Option<&[u8]> {
        self.photos.get(&who).map(Vec::as_slice)
    }

    /// Calls contact `who` `name` on this phone; blank gives back the name
    /// from their key. Returns the name as kept.
    pub fn rename(&mut self, who: PublicKey, name: &str) -> Result<String, NodeError> {
        let contact = self.contacts.get_mut(&who).ok_or(NodeError::NotAContact)?;
        let name = match clean(name) {
            n if n.is_empty() => first_name(&who),
            n => n,
        };
        let before = std::mem::replace(&mut contact.name, name.clone());
        let mut c = Changes::default();
        c.contacts.insert(who);
        if let Err(e) = self.commit(c) {
            if let Some(contact) = self.contacts.get_mut(&who) {
                contact.name = before;
            }
            return Err(e);
        }
        Ok(name)
    }

    /// What this phone calls `who`, contacts and removed ones alike (their
    /// old messages stay readable, so their name does too).
    pub fn name_of(&self, who: PublicKey) -> Option<&str> {
        let contact = self.contacts.get(&who);
        contact
            .or_else(|| self.removed.get(&who).map(|r| &r.contact))
            .map(|c| c.name.as_str())
    }

    /// Who `group` is with, for a name: its other active members, or if
    /// none are left, the people known here who once were.
    pub fn company(&self, group: GroupId) -> Vec<PublicKey> {
        let Some(g) = self.groups.get(&group) else {
            return Vec::new();
        };
        let mut others = g.active_members();
        others.retain(|m| *m != self.id());
        if others.is_empty() {
            let known = self.contacts.keys().chain(self.removed.keys());
            others = known.filter(|k| g.status(**k).is_some()).copied().collect();
        }
        others
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_one_visible_line() {
        assert_eq!(clean("  Sam \n the\tclimber "), "Sam the climber");
        assert_eq!(clean("\u{202E}maS\u{200B}"), "maS");
        assert_eq!(clean(" \u{200B} "), "");
        assert_eq!(clean("👩‍👧 Zoë"), "👩‍👧 Zoë", "emoji and accents stay");
        assert_eq!(clean(&"é".repeat(99)).chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn a_met_name_keeps_a_chosen_one() {
        let who = PublicKey([2; 33]);
        let sent = |name: &str| Profile {
            name: name.into(),
            photo: Vec::new(),
        };
        assert_eq!(met_name(None, &who, &sent(" Sam\u{202E} ")), "Sam");
        assert_eq!(met_name(None, &who, &sent(" \u{200B}")), first_name(&who));
        let default = first_name(&who);
        assert_eq!(met_name(Some(&default), &who, &sent("Sam")), "Sam");
        assert_eq!(met_name(Some("Mum"), &who, &sent("Sam")), "Mum");
    }
}

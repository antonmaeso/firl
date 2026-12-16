//! What this phone calls people. Names are the owner's own: they are kept
//! here and never sent anywhere.

use crate::node::{Node, NodeError};
use crate::persist::Changes;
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

impl Node {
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
}

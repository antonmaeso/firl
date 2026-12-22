//! A small DER reader: just enough for X.509 certificates and Android's
//! attestation extension. Every read is bounds-checked; anything it doesn't
//! understand is an error, never a panic (fuzzed by `attestation_proof`).

/// The input isn't the DER this reader expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bad;

/// Tag classes.
pub(crate) const UNIVERSAL: u8 = 0;
pub(crate) const CONTEXT: u8 = 2;

/// A tag: class, constructed bit and number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tag {
    pub class: u8,
    pub constructed: bool,
    pub number: u32,
}

impl Tag {
    pub const BOOLEAN: Tag = Tag::universal(1, false);
    pub const INTEGER: Tag = Tag::universal(2, false);
    pub const BIT_STRING: Tag = Tag::universal(3, false);
    pub const OCTET_STRING: Tag = Tag::universal(4, false);
    pub const NULL: Tag = Tag::universal(5, false);
    pub const OID: Tag = Tag::universal(6, false);
    pub const ENUMERATED: Tag = Tag::universal(10, false);
    pub const UTC_TIME: Tag = Tag::universal(23, false);
    pub const GENERALIZED_TIME: Tag = Tag::universal(24, false);
    pub const SEQUENCE: Tag = Tag::universal(16, true);
    pub const SET: Tag = Tag::universal(17, true);

    const fn universal(number: u32, constructed: bool) -> Tag {
        Tag {
            class: UNIVERSAL,
            constructed,
            number,
        }
    }

    /// `[number]` EXPLICIT (context-specific, constructed).
    pub const fn explicit(number: u32) -> Tag {
        Tag {
            class: CONTEXT,
            constructed: true,
            number,
        }
    }
}

/// One element: its tag, its contents and all its bytes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tlv<'a> {
    pub tag: Tag,
    pub value: &'a [u8],
    pub raw: &'a [u8],
}

impl<'a> Tlv<'a> {
    /// A reader over a constructed element's contents.
    pub fn reader(&self) -> Reader<'a> {
        Reader::new(self.value)
    }

    /// A non-negative INTEGER or ENUMERATED that fits in a `u64`.
    pub fn small_uint(&self) -> Result<u64, Bad> {
        let v = self.value;
        if v.is_empty() || v[0] & 0x80 != 0 {
            return Err(Bad);
        }
        let v = if v.len() > 1 && v[0] == 0 { &v[1..] } else { v };
        if v.len() > 8 {
            return Err(Bad);
        }
        Ok(v.iter().fold(0u64, |n, b| (n << 8) | u64::from(*b)))
    }

    /// A BOOLEAN.
    pub fn boolean(&self) -> Result<bool, Bad> {
        match self.value {
            [0] => Ok(false),
            [_] => Ok(true),
            _ => Err(Bad),
        }
    }

    /// A BIT STRING with no unused bits: its bytes.
    pub fn bit_string(&self) -> Result<&'a [u8], Bad> {
        match self.value.split_first() {
            Some((0, rest)) => Ok(rest),
            _ => Err(Bad),
        }
    }
}

/// Reads elements one after another from a slice.
#[derive(Debug, Clone)]
pub(crate) struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Reader { rest: bytes }
    }

    pub fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    fn byte(&mut self) -> Result<u8, Bad> {
        let (b, rest) = self.rest.split_first().ok_or(Bad)?;
        self.rest = rest;
        Ok(*b)
    }

    /// The next element.
    pub fn next_tlv(&mut self) -> Result<Tlv<'a>, Bad> {
        let start = self.rest;
        let first = self.byte()?;
        let mut number = u32::from(first & 0x1f);
        if number == 0x1f {
            number = 0;
            for i in 0.. {
                let b = self.byte()?;
                if (i == 0 && b == 0x80) || i == 4 {
                    return Err(Bad);
                }
                number = (number << 7) | u32::from(b & 0x7f);
                if b & 0x80 == 0 {
                    break;
                }
            }
            if number < 0x1f {
                return Err(Bad);
            }
        }
        let tag = Tag {
            class: first >> 6,
            constructed: first & 0x20 != 0,
            number,
        };
        let len = match self.byte()? {
            n @ 0..=0x7f => usize::from(n),
            n @ 0x81..=0x84 => {
                let mut len = 0usize;
                for _ in 0..(n & 0x7f) {
                    len = (len << 8) | usize::from(self.byte()?);
                }
                len
            }
            // Indefinite lengths (BER) and lengths past 4 GiB.
            _ => return Err(Bad),
        };
        if len > self.rest.len() {
            return Err(Bad);
        }
        let (value, rest) = self.rest.split_at(len);
        self.rest = rest;
        let raw = &start[..start.len() - rest.len()];
        Ok(Tlv { tag, value, raw })
    }

    /// The next element, which must have `tag`.
    pub fn expect(&mut self, tag: Tag) -> Result<Tlv<'a>, Bad> {
        let t = self.next_tlv()?;
        if t.tag == tag {
            Ok(t)
        } else {
            Err(Bad)
        }
    }

    /// The next element if it has `tag`; otherwise nothing is read.
    pub fn optional(&mut self, tag: Tag) -> Result<Option<Tlv<'a>>, Bad> {
        let mut peek = self.clone();
        match peek.next_tlv() {
            Ok(t) if t.tag == tag => {
                *self = peek;
                Ok(Some(t))
            }
            Ok(_) => Ok(None),
            Err(_) if self.rest.is_empty() => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Fails unless everything was read.
    pub fn finish(&self) -> Result<(), Bad> {
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err(Bad)
        }
    }
}

/// The single element `bytes` hold, with `tag`.
pub(crate) fn single(bytes: &[u8], tag: Tag) -> Result<Tlv<'_>, Bad> {
    let mut r = Reader::new(bytes);
    let t = r.expect(tag)?;
    r.finish()?;
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_short_long_and_high_tag_forms() {
        // [704] EXPLICIT { NULL }, then a 200-byte OCTET STRING.
        let mut bytes = vec![0xbf, 0x85, 0x40, 0x02, 0x05, 0x00, 0x04, 0x81, 200];
        bytes.extend([7u8; 200]);
        let mut r = Reader::new(&bytes);
        let t = r.next_tlv().unwrap();
        assert_eq!(t.tag, Tag::explicit(704));
        assert_eq!(t.value, [0x05, 0x00]);
        assert_eq!(t.raw.len(), 6);
        let o = r.expect(Tag::OCTET_STRING).unwrap();
        assert_eq!(o.value.len(), 200);
        r.finish().unwrap();
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        for bad in [
            &[0x04, 0x05, 1, 2][..],                     // longer than the input
            &[0x04, 0x80, 0, 0],                         // indefinite length
            &[0x04, 0x85, 0, 0, 0, 0, 1],                // too long a length
            &[0x1f, 0x80, 0x01, 0x00],                   // padded tag number
            &[0x1f, 0x05, 0x00],                         // short tag in long form
            &[0x1f, 0x81, 0x81, 0x81, 0x81, 0x01, 0x00], // tag number past 4 bytes
            &[0x04],                                     // no length
        ] {
            assert_eq!(Reader::new(bad).next_tlv().map(|_| ()), Err(Bad), "{bad:?}");
        }
    }

    #[test]
    fn integers_must_be_small_and_not_negative() {
        fn int(v: &[u8]) -> Tlv<'_> {
            Tlv {
                tag: Tag::INTEGER,
                value: v,
                raw: v,
            }
        }
        assert_eq!(int(&[0x00, 0x80]).small_uint(), Ok(128));
        assert_eq!(int(&[0x05]).small_uint(), Ok(5));
        assert_eq!(int(&[0x80]).small_uint(), Err(Bad));
        assert_eq!(int(&[]).small_uint(), Err(Bad));
        assert_eq!(int(&[1; 9]).small_uint(), Err(Bad));
    }

    #[test]
    fn optional_leaves_other_tags_unread() {
        let bytes = [0x02, 0x01, 0x07];
        let mut r = Reader::new(&bytes);
        assert!(r.optional(Tag::BOOLEAN).unwrap().is_none());
        assert!(r.optional(Tag::INTEGER).unwrap().is_some());
        assert!(r.optional(Tag::INTEGER).unwrap().is_none());
    }
}

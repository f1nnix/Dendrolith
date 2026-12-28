//! The name of an object.

use std::fmt;

/// 20 bytes, or 32 in a repository of SHA-256; the rest is zero.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Oid([u8; 32]);

fn digit(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

impl Oid {
    pub const NONE: Oid = Oid([0; 32]);

    pub fn read(hex: &[u8]) -> Option<Oid> {
        if hex.len() != 40 && hex.len() != 64 {
            return None;
        }
        let mut b = [0; 32];
        for (i, p) in hex.as_chunks::<2>().0.iter().enumerate() {
            b[i] = digit(p[0])? << 4 | digit(p[1])?;
        }
        Some(Oid(b))
    }
    pub fn parse(s: &str) -> Option<Oid> {
        Oid::read(s.as_bytes())
    }
    pub fn is_none(&self) -> bool {
        self.0 == [0; 32]
    }
    fn len(&self) -> usize {
        if self.0[20..].iter().all(|b| *b == 0) { 20 } else { 32 }
    }
    pub fn short(&self) -> String {
        let mut s = self.to_string();
        s.truncate(8);
        s
    }
    /// Whether the name begins with these digits.
    pub fn begins(&self, hex: &str) -> bool {
        hex.len() <= self.len() * 2 && hex.bytes().enumerate().all(|(i, c)| digit(c) == Some(if i % 2 == 0 { self.0[i / 2] >> 4 } else { self.0[i / 2] & 15 }))
    }
}

impl fmt::Display for Oid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in &self.0[..self.len()] {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}
impl fmt::Debug for Oid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.short())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes() {
        let s = "0123456789abcdef0123456789abcdef01234567";
        let o = Oid::parse(s).unwrap();
        assert_eq!((o.to_string().as_str(), o.short().as_str()), (s, "01234567"));
        assert!(!o.begins("0123ABC") && o.begins("01234") && o.begins(""));
        assert!(Oid::parse("xyz").is_none() && Oid::NONE.is_none());
        let long = "ab".repeat(32);
        assert_eq!(Oid::parse(&long).unwrap().to_string(), long);
    }
}

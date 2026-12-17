//! Length-bounded containers whose `Deserialize` impls reject oversize input *before* allocating.
//!
//! `postcard` reads a varint length and then borrows from the input slice; our visitors check the
//! borrowed length against `MAX` before copying, so a hostile length prefix can never trigger a
//! large allocation.

use core::fmt;
use core::marker::PhantomData;
use core::ops::Deref;

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ProtoError;

// ---------------------------------------------------------------------------------------------
// BStr
// ---------------------------------------------------------------------------------------------

/// UTF-8 string of at most `MAX` bytes.
#[derive(Clone, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct BStr<const MAX: usize>(String);

impl<const MAX: usize> BStr<MAX> {
    /// Wrap `s`, failing if it is longer than `MAX` bytes.
    pub fn new(s: impl Into<String>) -> Result<Self, ProtoError> {
        let s = s.into();
        if s.len() > MAX {
            return Err(ProtoError::Limit(format!(
                "string {} > {MAX} bytes",
                s.len()
            )));
        }
        Ok(Self(s))
    }

    /// Wrap `s`, truncating at a char boundary so it fits in `MAX` bytes.
    pub fn truncated(s: &str) -> Self {
        if s.len() <= MAX {
            return Self(s.to_owned());
        }
        let mut end = MAX;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        Self(s[..end].to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl<const MAX: usize> Deref for BStr<MAX> {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl<const MAX: usize> fmt::Debug for BStr<MAX> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl<const MAX: usize> fmt::Display for BStr<MAX> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl<const MAX: usize> Serialize for BStr<MAX> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl<'de, const MAX: usize> Deserialize<'de> for BStr<MAX> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<const M: usize>;
        impl<const M: usize> Visitor<'_> for V<M> {
            type Value = BStr<M>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a string of at most {M} bytes")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                if v.len() > M {
                    return Err(E::invalid_length(v.len(), &self));
                }
                Ok(BStr(v.to_owned()))
            }
            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                if v.len() > M {
                    return Err(E::invalid_length(v.len(), &self));
                }
                Ok(BStr(v))
            }
        }
        d.deserialize_str(V::<MAX>)
    }
}

// ---------------------------------------------------------------------------------------------
// BBytes
// ---------------------------------------------------------------------------------------------

/// Byte string of at most `MAX` bytes.
#[derive(Clone, PartialEq, Eq, Hash, Default)]
pub struct BBytes<const MAX: usize>(Vec<u8>);

impl<const MAX: usize> BBytes<MAX> {
    pub fn new(b: impl Into<Vec<u8>>) -> Result<Self, ProtoError> {
        let b = b.into();
        if b.len() > MAX {
            return Err(ProtoError::Limit(format!("bytes {} > {MAX}", b.len())));
        }
        Ok(Self(b))
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }

    pub fn into_vec(self) -> Vec<u8> {
        self.0
    }
}

impl<const MAX: usize> Deref for BBytes<MAX> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl<const MAX: usize> fmt::Debug for BBytes<MAX> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BBytes({} bytes)", self.0.len())
    }
}

impl<const MAX: usize> Serialize for BBytes<MAX> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(&self.0)
    }
}

impl<'de, const MAX: usize> Deserialize<'de> for BBytes<MAX> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<const M: usize>;
        impl<const M: usize> Visitor<'_> for V<M> {
            type Value = BBytes<M>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "at most {M} bytes")
            }
            fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<Self::Value, E> {
                if v.len() > M {
                    return Err(E::invalid_length(v.len(), &self));
                }
                Ok(BBytes(v.to_vec()))
            }
            fn visit_byte_buf<E: de::Error>(self, v: Vec<u8>) -> Result<Self::Value, E> {
                if v.len() > M {
                    return Err(E::invalid_length(v.len(), &self));
                }
                Ok(BBytes(v))
            }
        }
        d.deserialize_bytes(V::<MAX>)
    }
}

// ---------------------------------------------------------------------------------------------
// BVec
// ---------------------------------------------------------------------------------------------

/// Sequence of at most `MAX` elements.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct BVec<T, const MAX: usize>(Vec<T>);

impl<T, const MAX: usize> Default for BVec<T, MAX> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T, const MAX: usize> BVec<T, MAX> {
    pub fn new(v: Vec<T>) -> Result<Self, ProtoError> {
        if v.len() > MAX {
            return Err(ProtoError::Limit(format!("list {} > {MAX} items", v.len())));
        }
        Ok(Self(v))
    }

    /// Keep at most `MAX` leading elements.
    pub fn truncated(mut v: Vec<T>) -> Self {
        v.truncate(MAX);
        Self(v)
    }

    pub fn into_vec(self) -> Vec<T> {
        self.0
    }
}

impl<T, const MAX: usize> Deref for BVec<T, MAX> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.0
    }
}

impl<T: fmt::Debug, const MAX: usize> fmt::Debug for BVec<T, MAX> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl<T: Serialize, const MAX: usize> Serialize for BVec<T, MAX> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de, T: Deserialize<'de>, const MAX: usize> Deserialize<'de> for BVec<T, MAX> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T, const M: usize>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>, const M: usize> Visitor<'de> for V<T, M> {
            type Value = BVec<T, M>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a sequence of at most {M} items")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let hint = seq.size_hint().unwrap_or(0);
                if hint > M {
                    return Err(de::Error::invalid_length(hint, &self));
                }
                let mut out = Vec::with_capacity(hint);
                while let Some(item) = seq.next_element()? {
                    if out.len() == M {
                        return Err(de::Error::invalid_length(M + 1, &self));
                    }
                    out.push(item);
                }
                Ok(BVec(out))
            }
        }
        d.deserialize_seq(V::<T, MAX>(PhantomData))
    }
}

// ---------------------------------------------------------------------------------------------
// Ext — append-only struct extension field
// ---------------------------------------------------------------------------------------------

/// A trailing extension field (AGENTS.md §3.4: "structs may only gain fields at the end wrapped
/// in `Option<_>`").
///
/// `postcard` is not self-describing, so a plain `Option<T>` appended to a struct would make *new*
/// decoders fail on payloads from *old* senders (unexpected end of input). `Ext<T>` decodes an
/// absent tail as `None`. It must only ever be used for the **last** fields of a struct.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Ext<T>(pub Option<T>);

impl<T: Serialize> Serialize for Ext<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Ext<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // An old sender simply omitted this field: postcard reports end-of-input, which we map to
        // `None`. Any other malformed content inside a *present* tail also degrades to `None`,
        // which is safe because extension fields are optional by definition.
        Ok(Ext(Option::<T>::deserialize(d).unwrap_or(None)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bstr_rejects_oversize_on_decode() {
        let long = "x".repeat(10);
        let bytes = postcard::to_allocvec(&long).unwrap();
        assert!(postcard::from_bytes::<BStr<9>>(&bytes).is_err());
        assert_eq!(
            postcard::from_bytes::<BStr<10>>(&bytes).unwrap().as_str(),
            long
        );
    }

    #[test]
    fn bstr_hostile_length_prefix_does_not_allocate() {
        // varint length = 2^32-1 with no data following: must fail cleanly.
        let bytes = [0xff, 0xff, 0xff, 0xff, 0x0f];
        assert!(postcard::from_bytes::<BStr<4096>>(&bytes).is_err());
    }

    #[test]
    fn bstr_truncated_respects_char_boundary() {
        let s = BStr::<4>::truncated("aé€"); // 1 + 2 + 3 bytes
        assert_eq!(s.as_str(), "aé");
    }

    #[test]
    fn bvec_rejects_too_many() {
        let v: Vec<u8> = vec![1, 2, 3];
        let bytes = postcard::to_allocvec(&v).unwrap();
        assert!(postcard::from_bytes::<BVec<u8, 2>>(&bytes).is_err());
        assert_eq!(
            &*postcard::from_bytes::<BVec<u8, 3>>(&bytes).unwrap(),
            &[1, 2, 3]
        );
    }

    #[test]
    fn ext_tail_is_backward_compatible() {
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct V1 {
            a: u8,
        }
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct V2 {
            a: u8,
            b: Ext<u32>,
        }
        let old = postcard::to_allocvec(&V1 { a: 7 }).unwrap();
        let v2: V2 = postcard::from_bytes(&old).unwrap();
        assert_eq!(v2, V2 { a: 7, b: Ext(None) });

        let new = postcard::to_allocvec(&V2 {
            a: 7,
            b: Ext(Some(9)),
        })
        .unwrap();
        let (v1, rest) = postcard::take_from_bytes::<V1>(&new).unwrap();
        assert_eq!(v1, V1 { a: 7 });
        assert!(
            !rest.is_empty(),
            "old decoder sees (and ignores) trailing extension bytes"
        );
        assert_eq!(postcard::from_bytes::<V2>(&new).unwrap().b, Ext(Some(9)));
    }
}

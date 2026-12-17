/// Defines an *open* enum: known variants plus `Unknown(u8)`, encoded as a single `u8`.
///
/// Open enums let peers append new variants without breaking older decoders
/// (append-only rule, AGENTS.md §3.4). Never renumber an existing variant.
macro_rules! open_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident { $( $(#[$vmeta:meta])* $var:ident = $val:literal ),* $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $( $(#[$vmeta])* $var, )*
            /// A value this build does not know about (sent by a newer peer).
            Unknown(u8),
        }

        impl $name {
            /// Wire value.
            pub const fn to_u8(self) -> u8 {
                match self {
                    $( Self::$var => $val, )*
                    Self::Unknown(v) => v,
                }
            }
            /// Parse a wire value; unknown values are preserved.
            pub const fn from_u8(v: u8) -> Self {
                match v {
                    $( $val => Self::$var, )*
                    other => Self::Unknown(other),
                }
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_u8(self.to_u8())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                Ok(Self::from_u8(<u8 as serde::Deserialize>::deserialize(d)?))
            }
        }
    };
}

//! Opaque ids.
//!
//! Each id is a string that is stored and compared but never parsed. A type per
//! kind of id keeps a node id from being passed where a step id is wanted.

/// Declares a newtype over `String` that serialises as a bare string.
macro_rules! string_newtype {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(
            Debug,
            Clone,
            PartialEq,
            Eq,
            Hash,
            PartialOrd,
            Ord,
            ::serde::Serialize,
            ::serde::Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// Wraps a string without changing it.
            pub fn new(id: impl Into<String>) -> Self {
                Self(id.into())
            }

            /// The value as text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<String> for $name {
            fn from(id: String) -> Self {
                Self(id)
            }
        }

        impl From<&str> for $name {
            fn from(id: &str) -> Self {
                Self(id.to_owned())
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }
    };
}

pub(crate) use string_newtype;

string_newtype! {
    /// The id of a graph node, exactly as graphify wrote it.
    ///
    /// It is never trimmed, re-cased or rebuilt, so a coding agent that uses
    /// graphify's own tools and Cairn name the same node the same way.
    NodeId
}

string_newtype! {
    /// The id of a [`HierarchyItem`](crate::HierarchyItem), minted by Cairn.
    HierarchyId
}

string_newtype! {
    /// The id of an [`Area`](crate::Area), minted by Cairn. It stays the same
    /// while the code is unchanged.
    AreaId
}

string_newtype! {
    /// The id of a [`Path`](crate::Path), minted by Cairn.
    PathId
}

string_newtype! {
    /// The id of a [`Step`](crate::Step), minted by Cairn. It names one step,
    /// so progress is keyed by step alone. The same step can stand in a
    /// generated path and in a plan; within one path it appears once.
    StepId
}

string_newtype! {
    /// The id of a [`Domain`](crate::Domain), minted by Cairn.
    DomainId
}

string_newtype! {
    /// The id of a [`DomainFlow`](crate::DomainFlow), minted by Cairn.
    FlowId
}

//! Compiles the programs in the repository's README, which no published crate can include: its
//! package holds only its own directory.

#[cfg(doctest)]
#[doc = include_str!("../../../../../README.md")]
struct Readme;

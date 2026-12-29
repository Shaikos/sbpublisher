//! Everything sbpublisher knows about s&box addons that does not need Steam.
//!
//! The rules follow the editor's publisher, `Sandbox.Tools/Utility/ProjectPublisher` in
//! <https://github.com/Facepunch/sbox-public>, so both tools upload the same files.

mod compiled;
mod copy;
mod error;
mod installed;
mod manifest;
mod metadata;
mod project;
mod rules;
mod staging;

pub use error::SboxError;
pub use installed::{InstalledItem, ItemFile};
pub use manifest::{FileEntry, Manifest, Warning};
pub use metadata::{item_metadata, steam_metadata, tags, API_VERSION};
pub use project::Project;
pub use staging::Staged;

#[cfg(test)]
mod reference_tests;
#[cfg(test)]
mod testing;

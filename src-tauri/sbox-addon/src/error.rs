use std::fmt::{self, Display};

/// Displayed as `KEY` or `KEY:data`, the form the interface translates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SboxError {
	NoProject,
	MultipleProjects,
	InvalidProject(String),
	UnsupportedType(String),
	MissingTarget,
	StandaloneOnly,
	ReferencedOnly,
	NoFiles,
	DuplicatePath(String),
	/// A file changed between the listing and the copy.
	FileChanged(String),
	/// The item would be copied onto itself.
	DestinationOverlap,
	Io(String),
}

impl SboxError {
	pub(crate) fn io(path: &std::path::Path, error: impl Display) -> SboxError {
		SboxError::Io(format!("{} ({error})", path.display()))
	}
}

impl Display for SboxError {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			SboxError::NoProject => write!(f, "ERR_SBOX_NO_PROJECT"),
			SboxError::MultipleProjects => write!(f, "ERR_SBOX_MULTIPLE_PROJECTS"),
			SboxError::InvalidProject(reason) => write!(f, "ERR_SBOX_INVALID_PROJECT:{reason}"),
			SboxError::UnsupportedType(kind) => write!(f, "ERR_SBOX_UNSUPPORTED_TYPE:{kind}"),
			SboxError::MissingTarget => write!(f, "ERR_SBOX_MISSING_TARGET"),
			SboxError::StandaloneOnly => write!(f, "ERR_SBOX_STANDALONE_ONLY"),
			SboxError::ReferencedOnly => write!(f, "ERR_SBOX_REFERENCED_ONLY"),
			SboxError::NoFiles => write!(f, "ERR_SBOX_NO_FILES"),
			SboxError::DuplicatePath(path) => write!(f, "ERR_SBOX_DUPLICATE_PATH:{path}"),
			SboxError::FileChanged(path) => write!(f, "ERR_SBOX_FILE_CHANGED:{path}"),
			SboxError::DestinationOverlap => write!(f, "ERR_SBOX_DESTINATION_OVERLAP"),
			SboxError::Io(reason) => write!(f, "ERR_PATH_IO_ERROR:{reason}"),
		}
	}
}
impl std::error::Error for SboxError {}

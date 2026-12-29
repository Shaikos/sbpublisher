use std::{
	fs::{self, File},
	io::{Read, Write},
	path::Path,
};

use crate::SboxError;

pub(crate) struct CopiedFile<'a> {
	pub path: &'a str,
	pub source: &'a Path,
	pub size: u64,
}

/// Copies the files into `root`. `progress` gets the bytes copied so far and returns `false` to give up, which makes
/// this return `false` too.
pub(crate) fn copy_files<'a>(
	root: &Path,
	files: impl IntoIterator<Item = CopiedFile<'a>>,
	mut progress: impl FnMut(u64) -> bool,
) -> Result<bool, SboxError> {
	let mut buffer = vec![0; 1024 * 1024];
	let mut total = 0;
	for file in files {
		let target = root.join(file.path);
		let folder = target.parent().unwrap_or(root);
		fs::create_dir_all(folder).map_err(|error| SboxError::io(folder, error))?;

		let mut input = File::open(file.source).map_err(|error| SboxError::io(file.source, error))?;
		let mut output = File::create(&target).map_err(|error| SboxError::io(&target, error))?;
		let start = total;
		loop {
			let read = input.read(&mut buffer).map_err(|error| SboxError::io(file.source, error))?;
			if read == 0 {
				break;
			}
			output.write_all(&buffer[..read]).map_err(|error| SboxError::io(&target, error))?;
			total += read as u64;
			if !progress(total) {
				return Ok(false);
			}
		}
		if total - start != file.size {
			return Err(SboxError::FileChanged(file.path.to_owned()));
		}
	}
	Ok(true)
}

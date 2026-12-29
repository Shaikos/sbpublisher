use std::{
	fs::{self, File},
	io::{Read, Write},
	path::Path,
};

use tempfile::TempDir;

use crate::{manifest::METADATA_FILE, Manifest, SboxError};

/// The folder handed to Steam. It is deleted when this is dropped.
#[derive(Debug)]
pub struct Staged(TempDir);

impl Staged {
	/// Copies the files into a new folder under `temp`. `progress` gets the bytes copied so far and returns
	/// `false` to give up.
	pub fn create(
		temp: &Path,
		manifest: &Manifest,
		metadata: &str,
		mut progress: impl FnMut(u64) -> bool,
	) -> Result<Option<Staged>, SboxError> {
		fs::create_dir_all(temp).map_err(|error| SboxError::io(temp, error))?;
		let staged = Staged(tempfile::Builder::new().prefix("publish-").tempdir_in(temp).map_err(|error| SboxError::io(temp, error))?);

		let mut buffer = vec![0; 1024 * 1024];
		let mut total = 0;
		for file in &manifest.files {
			let target = staged.path().join(&file.path);
			let folder = target.parent().unwrap_or(staged.path());
			fs::create_dir_all(folder).map_err(|error| SboxError::io(folder, error))?;

			let mut input = File::open(&file.source).map_err(|error| SboxError::io(&file.source, error))?;
			let mut output = File::create(&target).map_err(|error| SboxError::io(&target, error))?;
			let start = total;
			loop {
				let read = input.read(&mut buffer).map_err(|error| SboxError::io(&file.source, error))?;
				if read == 0 {
					break;
				}
				output.write_all(&buffer[..read]).map_err(|error| SboxError::io(&target, error))?;
				total += read as u64;
				if !progress(total) {
					return Ok(None);
				}
			}
			if total - start != file.size {
				return Err(SboxError::FileChanged(file.path.clone()));
			}
		}

		let target = staged.path().join(METADATA_FILE);
		fs::write(&target, metadata).map_err(|error| SboxError::io(&target, error))?;
		Ok(Some(staged))
	}

	pub fn path(&self) -> &Path {
		self.0.path()
	}
}

#[cfg(test)]
mod tests {
	use std::fs;

	use super::*;
	use crate::{
		testing::{project, write, SBPROJ},
		Project,
	};

	fn entries(path: &Path) -> usize {
		fs::read_dir(path).unwrap().count()
	}

	#[test]
	fn copies_the_files_then_cleans_up() {
		let dir = project(SBPROJ, &[("Assets/A/b.csx", b"script")]);
		let manifest = Manifest::build(&Project::open(dir.path()).unwrap(), None).unwrap();
		let temp = tempfile::tempdir().unwrap();
		let root = temp.path().join("not/there/yet");

		let mut copied = 0;
		let staged = Staged::create(&root, &manifest, "{}", |bytes| {
			copied = bytes;
			true
		})
		.unwrap()
		.unwrap();
		assert_eq!(copied, 6);
		assert_eq!(fs::read(staged.path().join("a/b.csx")).unwrap(), b"script");
		assert_eq!(fs::read(staged.path().join("metadata.json")).unwrap(), b"{}");
		assert_eq!(entries(staged.path()), 2);

		drop(staged);
		assert_eq!(entries(&root), 0);
	}

	#[test]
	fn refuses_a_file_that_changed() {
		let dir = project(SBPROJ, &[("Assets/a.csx", b"script")]);
		let manifest = Manifest::build(&Project::open(dir.path()).unwrap(), None).unwrap();
		write(dir.path(), "Assets/a.csx", b"longer script");
		let temp = tempfile::tempdir().unwrap();
		let error = Staged::create(temp.path(), &manifest, "{}", |_| true).unwrap_err();
		assert_eq!(error, SboxError::FileChanged("a.csx".into()));
		assert_eq!(entries(temp.path()), 0);
	}

	#[test]
	fn stops_when_cancelled() {
		let dir = project(SBPROJ, &[("Assets/a.csx", b"1"), ("Assets/b.csx", b"1")]);
		let manifest = Manifest::build(&Project::open(dir.path()).unwrap(), None).unwrap();
		let temp = tempfile::tempdir().unwrap();
		assert!(Staged::create(temp.path(), &manifest, "{}", |_| false).unwrap().is_none());
		assert_eq!(entries(temp.path()), 0);
	}
}

//! Compares sbpublisher with the editor: what we would upload against what it did upload.
//!
//! `SBPUBLISHER_REFERENCE="project=installed item;..." cargo test -p sbox-addon -- --ignored`
//!
//! Read only. The project must not have changed since the editor published it.

use std::{collections::BTreeMap, fs, path::Path};

use serde_json::Value;
use walkdir::WalkDir;

use crate::{item_metadata, Manifest, Project, Staged};

fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
	WalkDir::new(root)
		.into_iter()
		.map(Result::unwrap)
		.filter(|entry| entry.file_type().is_file())
		.map(|entry| {
			let path = entry.path().strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/");
			(path, fs::read(entry.path()).unwrap())
		})
		.collect()
}

fn metadata(files: &mut BTreeMap<String, Vec<u8>>) -> (Value, Value) {
	let mut metadata: Value = serde_json::from_slice(&files.remove("metadata.json").unwrap()).unwrap();
	let mut meta: Value = serde_json::from_str(metadata["Meta"].take().as_str().unwrap()).unwrap();
	// Only there from the second upload on
	meta.as_object_mut().unwrap().remove("WorkshopId");
	(metadata, meta)
}

#[test]
#[ignore = "needs SBPUBLISHER_REFERENCE"]
fn uploads_what_the_editor_did() {
	let engine = std::env::var_os("FACEPUNCH_ENGINE");
	let pairs = std::env::var("SBPUBLISHER_REFERENCE").unwrap();
	for pair in pairs.split(';') {
		let (project, item) = pair.split_once('=').unwrap();
		let project = Project::open(Path::new(project)).unwrap();
		let manifest = Manifest::build(&project, engine.as_deref().map(Path::new)).unwrap();
		let temp = tempfile::tempdir().unwrap();
		let staged = Staged::create(temp.path(), &manifest, &item_metadata(&project, &project.title), |_| true).unwrap().unwrap();

		let (mut ours, mut theirs) = (files(staged.path()), files(Path::new(item)));
		assert_eq!(metadata(&mut ours), metadata(&mut theirs), "{}", project.title);
		assert_eq!(ours.keys().collect::<Vec<_>>(), theirs.keys().collect::<Vec<_>>(), "{}", project.title);
		assert!(ours == theirs, "{}: contents differ", project.title);
		println!("{}: {} files identical, warnings: {:?}", project.title, ours.len(), manifest.warnings);
	}
}

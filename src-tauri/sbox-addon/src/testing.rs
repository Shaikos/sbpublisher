use std::{fs, path::Path};

use tempfile::TempDir;

pub const SBPROJ: &str = r#"{
  "Title": "My Addon",
  "Type": "addon",
  "Org": "local",
  "Ident": "myaddon",
  "Schema": 1,
  "IncludeSourceFiles": false,
  "Resources": "/myaddon/*",
  "PublishUsedAssetsOnly": false,
  "IsStandaloneOnly": false,
  "Metadata": {
    "StartupScene": "scenes/main.scene",
    "ParentPackage": "facepunch.sandbox"
  }
}"#;

/// A project folder with this `.sbproj` and these files, given relative to it.
pub fn project(sbproj: &str, files: &[(&str, &[u8])]) -> TempDir {
	let dir = tempfile::tempdir().unwrap();
	fs::create_dir(dir.path().join("Assets")).unwrap();
	fs::write(dir.path().join("myaddon.sbproj"), sbproj).unwrap();
	for (path, contents) in files {
		write(dir.path(), path, contents);
	}
	dir
}

pub fn write(root: &Path, path: &str, contents: &[u8]) {
	let path = root.join(path);
	fs::create_dir_all(path.parent().unwrap()).unwrap();
	fs::write(path, contents).unwrap();
}

/// A compiled resource holding only a `RERL` block with these references.
pub fn compiled(references: &[&str]) -> Vec<u8> {
	let mut block = Vec::new();
	block.extend(8u32.to_le_bytes());
	block.extend((references.len() as u32).to_le_bytes());
	let mut strings = Vec::new();
	for (i, reference) in references.iter().enumerate() {
		let field = 8 + i * 16 + 8;
		let string = 8 + references.len() * 16 + strings.len();
		block.extend((i as u64).to_le_bytes());
		block.extend(((string - field) as i64).to_le_bytes());
		strings.extend(reference.as_bytes());
		strings.push(0);
	}
	block.extend(strings);

	let mut data = Vec::new();
	data.extend(((28 + block.len()) as u32).to_le_bytes());
	data.extend(12u16.to_le_bytes());
	data.extend(1u16.to_le_bytes());
	data.extend(8u32.to_le_bytes()); // blocks start at 8 + 8
	data.extend(1u32.to_le_bytes());
	data.extend(b"RERL");
	data.extend(8u32.to_le_bytes()); // from this field, at 20, to 28
	data.extend((block.len() as u32).to_le_bytes());
	data.extend(block);
	data
}

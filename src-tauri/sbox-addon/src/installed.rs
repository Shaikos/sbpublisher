use std::{
	fs,
	path::{Component, Path, PathBuf},
	time::UNIX_EPOCH,
};

use serde::Serialize;
use serde_json::Value;
use walkdir::WalkDir;

use crate::{
	copy::{copy_files, CopiedFile},
	manifest::METADATA_FILE,
	SboxError,
};

/// An item Steam downloaded: an addon, but also a map, a dupe...
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledItem {
	pub path: PathBuf,
	pub title: Option<String>,
	/// `addon`, `map`, `dupe`... Unknown when the item does not describe itself.
	pub kind: Option<String>,
	pub size: u64,
	/// In seconds since 1970.
	pub modified: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ItemFile {
	/// Relative to the item, with `/`.
	pub path: String,
	pub size: u64,
}

/// Longer titles are cut in folder names, which file systems limit to 255 characters.
const MAX_NAME: usize = 100;

/// Names Windows keeps for devices.
const RESERVED: [&str; 22] = [
	"con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3",
	"lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

impl InstalledItem {
	pub fn open(path: &Path) -> Result<InstalledItem, SboxError> {
		let mut item = InstalledItem { path: path.to_owned(), title: None, kind: None, size: 0, modified: 0 };
		let files = item.files()?;
		if files.is_empty() {
			return Err(SboxError::NoFiles);
		}
		item.size = files.iter().map(|file| file.size).sum();

		// Dupes only have the second one
		if let Some(metadata) = read_json(&path.join(METADATA_FILE)) {
			item.title = text(&metadata, "Title");
			item.kind = text(&metadata, "TypeName");
		} else if let Some(metadata) = read_json(&path.join("_meta.json")) {
			item.kind = text(&metadata, "Type");
		}

		let modified = path.metadata().and_then(|metadata| metadata.modified()).ok();
		item.modified = modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_secs());
		Ok(item)
	}

	pub fn files(&self) -> Result<Vec<ItemFile>, SboxError> {
		if !self.path.is_dir() {
			return Ok(Vec::new());
		}
		let mut files = Vec::new();
		// Links are not followed, and are neither files nor folders here
		for entry in WalkDir::new(&self.path) {
			let entry = entry.map_err(|error| SboxError::io(&self.path, error))?;
			if !entry.file_type().is_file() {
				continue;
			}
			let relative = entry.path().strip_prefix(&self.path).unwrap_or(entry.path());
			let size = entry.metadata().map_err(|error| SboxError::io(entry.path(), error))?.len();
			files.push(ItemFile { path: relative.to_string_lossy().replace('\\', "/"), size });
		}
		files.sort_unstable_by(|a, b| a.path.cmp(&b.path));
		Ok(files)
	}

	/// The full path of one of the item's files.
	pub fn file(&self, path: &str) -> Option<PathBuf> {
		let inside = Path::new(path).components().all(|component| matches!(component, Component::Normal(_)));
		let path = self.path.join(path);
		(inside && path.is_file()).then_some(path)
	}

	/// A name for a copy of this item, valid on every system.
	pub fn folder_name(&self, id: Option<u64>) -> String {
		let source = match &self.title {
			Some(title) => title.to_lowercase(),
			None => {
				let folder = self.path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
				// The id is added below
				if id.is_some_and(|id| folder == id.to_string()) { String::new() } else { folder }
			}
		};

		let words: Vec<_> = source.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
		let mut name: String = words.join("_").chars().take(MAX_NAME).collect();
		if name.is_empty() {
			name.push_str("item");
		}
		match id {
			Some(id) => name.push_str(&format!("_{id}")),
			None if RESERVED.contains(&name.as_str()) => name.push_str("_item"),
			None => {}
		}
		name
	}

	/// Refuses a destination that shares files with the item. To be called before clearing that destination.
	pub fn check_destination(&self, destination: &Path) -> Result<(), SboxError> {
		let item = resolve(&self.path)?;
		let destination = resolve(destination)?;
		if item.starts_with(&destination) || destination.starts_with(&item) {
			return Err(SboxError::DestinationOverlap);
		}
		Ok(())
	}

	/// Copies the item's files into `destination`. `progress` gets the bytes copied so far and returns `false` to give
	/// up, which makes this return `false` too. A folder this created does not outlive a failure.
	pub fn copy_to(&self, destination: &Path, progress: impl FnMut(u64) -> bool) -> Result<bool, SboxError> {
		self.check_destination(destination)?;
		let created = !destination.exists();

		let files: Vec<_> = self.files()?.into_iter().map(|file| (self.path.join(&file.path), file)).collect();
		let files = files.iter().map(|(source, file)| CopiedFile { path: &file.path, source, size: file.size });
		let result = copy_files(destination, files, progress);

		if created && result != Ok(true) {
			// Nothing more can be done about a folder that cannot be deleted
			let _ = fs::remove_dir_all(destination);
		}
		result
	}
}

fn read_json(path: &Path) -> Option<Value> {
	let contents = fs::read_to_string(path).ok()?;
	serde_json::from_str(contents.strip_prefix('\u{feff}').unwrap_or(&contents)).ok()
}

fn text(metadata: &Value, key: &str) -> Option<String> {
	let text = metadata.get(key)?.as_str()?.trim();
	(!text.is_empty()).then(|| text.to_owned())
}

/// The real path, which can end with folders that do not exist yet.
fn resolve(path: &Path) -> Result<PathBuf, SboxError> {
	let path = std::path::absolute(path).map_err(|error| SboxError::io(path, error))?;
	for ancestor in path.ancestors() {
		if let Ok(real) = ancestor.canonicalize() {
			return Ok(match path.strip_prefix(ancestor) {
				Ok(rest) if !rest.as_os_str().is_empty() => real.join(rest),
				_ => real,
			});
		}
	}
	Ok(path)
}

#[cfg(test)]
mod tests {
	use tempfile::TempDir;

	use super::*;
	use crate::testing::write;

	const METADATA: &str = r#"{ "Title": "Shaike's HUD: Modern!", "WorkshopId": 0, "TypeName": "addon", "Meta": "{}" }"#;

	fn item(files: &[(&str, &[u8])]) -> (TempDir, PathBuf) {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("3865894751");
		fs::create_dir(&path).unwrap();
		for (file, contents) in files {
			write(&path, file, contents);
		}
		(dir, path)
	}

	fn addon() -> (TempDir, InstalledItem) {
		let (dir, path) = item(&[("metadata.json", METADATA.as_bytes()), ("hud/b.csx", b"script"), ("hud/A.txt", b"text")]);
		(dir, InstalledItem::open(&path).unwrap())
	}

	fn titled(title: &str) -> InstalledItem {
		InstalledItem { path: PathBuf::new(), title: Some(title.to_owned()), kind: None, size: 0, modified: 0 }
	}

	#[test]
	fn reads_an_addon() {
		let (_dir, item) = addon();
		assert_eq!(item.title.as_deref(), Some("Shaike's HUD: Modern!"));
		assert_eq!(item.kind.as_deref(), Some("addon"));
		assert_eq!(item.size, METADATA.len() as u64 + 10);
		assert!(item.modified > 1_700_000_000);
		let files = item.files().unwrap();
		assert_eq!(files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), ["hud/A.txt", "hud/b.csx", "metadata.json"]);
		assert_eq!(files[1].size, 6);
	}

	#[test]
	fn reads_a_dupe() {
		let (_dir, path) = item(&[("_meta.json", br#"{ "Id": "1", "Type": "dupe" }"#), ("dupe.json", b"{}")]);
		let item = InstalledItem::open(&path).unwrap();
		assert_eq!(item.title, None);
		assert_eq!(item.kind.as_deref(), Some("dupe"));
	}

	#[test]
	fn survives_bad_metadata() {
		let (_dir, path) = item(&[("metadata.json", b"{ nope")]);
		let broken = InstalledItem::open(&path).unwrap();
		assert_eq!((broken.title, broken.kind, broken.size), (None, None, 6));

		let (_dir, path) = item(&[("metadata.json", format!("\u{feff}{METADATA}").as_bytes())]);
		assert_eq!(InstalledItem::open(&path).unwrap().kind.as_deref(), Some("addon"));

		let (_dir, path) = item(&[("metadata.json", br#"{ "Title": " ", "TypeName": "" }"#)]);
		let blank = InstalledItem::open(&path).unwrap();
		assert_eq!((blank.title, blank.kind), (None, None));
	}

	#[test]
	fn refuses_an_empty_folder() {
		let (_dir, path) = item(&[]);
		fs::create_dir(path.join("empty")).unwrap();
		assert_eq!(InstalledItem::open(&path), Err(SboxError::NoFiles));
		assert_eq!(InstalledItem::open(&path.join("missing")), Err(SboxError::NoFiles));
	}

	#[test]
	fn finds_only_its_own_files() {
		let (dir, item) = addon();
		write(dir.path(), "secret.txt", b"secret");
		assert_eq!(item.file("hud/A.txt"), Some(item.path.join("hud/A.txt")));
		assert_eq!(item.file("hud/missing.txt"), None);
		assert_eq!(item.file("hud"), None);
		assert_eq!(item.file("../secret.txt"), None);
		assert_eq!(item.file("hud/../../secret.txt"), None);
		assert_eq!(item.file(dir.path().join("secret.txt").to_str().unwrap()), None);
	}

	#[test]
	fn makes_safe_folder_names() {
		assert_eq!(titled("Shaike's HUD: Modern!").folder_name(Some(42)), "shaike_s_hud_modern_42");
		assert_eq!(titled("Shaike's HUD: Modern!").folder_name(None), "shaike_s_hud_modern");
		assert_eq!(titled("../été").folder_name(Some(42)), "été_42");
		assert_eq!(titled("CON").folder_name(None), "con_item");
		assert_eq!(titled("***").folder_name(None), "item");
		assert_eq!(titled("***").folder_name(Some(42)), "item_42");
		assert_eq!(titled(&"a".repeat(500)).folder_name(Some(42)), format!("{}_42", "a".repeat(100)));
		let untitled = InstalledItem { title: None, path: PathBuf::from("some/My Folder"), ..titled("") };
		assert_eq!(untitled.folder_name(None), "my_folder");
		let numbered = InstalledItem { title: None, path: PathBuf::from("590830/42"), ..titled("") };
		assert_eq!(numbered.folder_name(Some(42)), "item_42");
	}

	#[test]
	fn copies_everything() {
		let (dir, item) = addon();
		let target = dir.path().join("new/copy");
		let mut copied = 0;
		let done = item.copy_to(&target, |bytes| {
			copied = bytes;
			true
		});
		assert_eq!(done, Ok(true));
		assert_eq!(copied, item.size);
		assert_eq!(InstalledItem::open(&target).unwrap().files(), item.files());
		assert_eq!(fs::read(target.join("hud/b.csx")).unwrap(), b"script");
	}

	#[test]
	fn refuses_overlapping_destinations() {
		let (dir, item) = addon();
		for target in [item.path.clone(), item.path.join("new/folder"), item.path.join("hud/.."), dir.path().to_owned()] {
			assert_eq!(item.check_destination(&target), Err(SboxError::DestinationOverlap), "{target:?}");
			assert_eq!(item.copy_to(&target, |_| true), Err(SboxError::DestinationOverlap), "{target:?}");
		}
		assert_eq!(item.check_destination(&dir.path().join("3865894751_copy")), Ok(()));
		assert_eq!(item.files().unwrap().len(), 3);
	}

	#[test]
	fn leaves_nothing_behind_when_cancelled() {
		let (dir, item) = addon();
		let target = dir.path().join("copy");
		assert_eq!(item.copy_to(&target, |_| false), Ok(false));
		assert!(!target.exists());
	}

	#[test]
	fn keeps_existing_files_when_cancelled() {
		let (dir, item) = addon();
		let target = dir.path().join("copy");
		write(&target, "mine.txt", b"mine");
		assert_eq!(item.copy_to(&target, |_| false), Ok(false));
		assert_eq!(fs::read(target.join("mine.txt")).unwrap(), b"mine");
	}
}

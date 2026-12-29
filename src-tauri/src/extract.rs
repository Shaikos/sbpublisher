use std::{
	fs,
	path::{Path, PathBuf},
};

use rayon::ThreadPool;
use sbox_addon::SboxError;
use serde::{Deserialize, Serialize};

use crate::{game_addons::InstalledAddon, Transaction};

lazy_static! {
	pub static ref THREAD_POOL: ThreadPool = thread_pool!();
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default)]
pub enum ExtractionOverwriteMode {
	Overwrite,
	#[default]
	Recycle,
	Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ExtractDestination {
	#[default]
	#[serde(alias = "Addons")] // gmpublisher's, there is no such folder in s&box
	Temp,
	Downloads,
	/// path/to/addon/*
	Directory(PathBuf),
	/// path/to/addon/addon_name_123456790/*
	NamedDirectory(PathBuf),
}
impl ExtractDestination {
	/// Several items can't share a folder, they all have a `metadata.json`.
	pub fn per_item(self) -> ExtractDestination {
		match self {
			ExtractDestination::Directory(path) => ExtractDestination::NamedDirectory(path),
			destination => destination,
		}
	}

	fn folder(&self, name: &str) -> PathBuf {
		let parent = match self {
			ExtractDestination::Directory(path) => return path.to_owned(),
			ExtractDestination::NamedDirectory(path) => Some(path.to_owned()),
			ExtractDestination::Downloads => app_data!().downloads_dir().to_owned(),
			ExtractDestination::Temp => None,
		};
		parent.unwrap_or_else(|| app_data!().temp_dir().to_owned()).join(name)
	}
}

/// Makes room for a new copy, or finds another folder when that fails.
fn make_room(folder: PathBuf, mode: ExtractionOverwriteMode) -> PathBuf {
	let cleared = !folder.exists()
		|| match mode {
			ExtractionOverwriteMode::Overwrite => true,
			ExtractionOverwriteMode::Recycle => trash::delete(&folder).is_ok(),
			ExtractionOverwriteMode::Delete => fs::remove_dir_all(&folder).is_ok(),
		};
	if cleared {
		return folder;
	}
	let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
	let free = (1..=255).map(|i| folder.with_file_name(format!("{name} ({i})"))).find(|folder| !folder.exists());
	free.unwrap_or(folder)
}

/// Copies an installed item, and returns where. `None` when it was cancelled or failed, which the transaction knows.
pub fn extract(addon: &InstalledAddon, destination: &ExtractDestination, transaction: &Transaction) -> Option<PathBuf> {
	let copy = || -> Result<Option<PathBuf>, SboxError> {
		let mut folder = destination.folder(&addon.extracted_name);
		addon.item.check_destination(&folder)?;
		if !matches!(destination, ExtractDestination::Directory(_)) {
			let mode = app_data!().settings.read().extract_overwrite_mode;
			folder = make_room(folder, mode);
		}
		let size = addon.size.max(1) as f64;
		let done = addon.item.copy_to(&folder, |copied| {
			if transaction.aborted() {
				return false;
			}
			transaction.progress(copied as f64 / size);
			true
		})?;
		Ok(done.then_some(folder))
	};

	match copy() {
		Ok(folder) => {
			let folder = folder.filter(|_| !transaction.aborted())?;
			transaction.finished(folder.clone());
			Some(folder)
		}
		Err(error) => {
			println!("[Extract] {}: {}", addon.path.display(), error);
			if !transaction.aborted() {
				transaction.error(error.to_string(), turbonone!());
			}
			None
		}
	}
}

/// Items come from strangers: only files that can't run anything are opened.
fn is_harmless(path: &Path) -> bool {
	const HARMLESS: [&str; 16] = [
		"png", "jpg", "jpeg", "gif", "webp", "tga", "bmp", "wav", "mp3", "ogg", "flac", "mp4", "webm", "txt", "md", "json",
	];
	path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| HARMLESS.contains(&extension.to_lowercase().as_str()))
}

#[tauri::command(async)]
pub fn list_addon_files(path: PathBuf) -> Result<Vec<sbox_addon::ItemFile>, String> {
	let addon = InstalledAddon::open(&path).map_err(|error| error.to_string())?;
	addon.item.files().map_err(|error| error.to_string())
}

#[tauri::command(async)]
pub fn open_addon_file(path: PathBuf, file: String) {
	let Some(file) = InstalledAddon::open(&path).ok().and_then(|addon| addon.item.file(&file)) else { return };
	if is_harmless(&file) {
		crate::path::open(file);
	} else {
		crate::path::open_file_location(file);
	}
}

#[tauri::command(async)]
pub fn extract_addon(path: PathBuf, dest: ExtractDestination) -> Result<u32, String> {
	let addon = InstalledAddon::open(&path).map_err(|error| error.to_string())?;
	let transaction = transaction!();
	let id = transaction.id;
	THREAD_POOL.spawn(move || {
		if let Some(folder) = extract(&addon, &dest, &transaction) {
			crate::path::open(folder);
		}
	});
	Ok(id)
}

/// Copies the item folders picked in the downloader.
#[tauri::command(async)]
pub fn extract_addons(paths: Vec<PathBuf>) {
	let destination = app_data!().settings.read().extract_destination.clone().per_item();
	for path in paths {
		let destination = destination.clone();
		THREAD_POOL.spawn(move || {
			let addon = InstalledAddon::open(&path).ok().filter(InstalledAddon::is_known);
			let transaction = transaction!();
			let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
			webview_emit!("ExtractionStarted", (transaction.id, Some(path), name, addon.as_ref().and_then(|addon| addon.id)));
			match addon {
				Some(addon) => {
					transaction.data((addon.title.clone(), addon.size));
					extract(&addon, &destination, &transaction);
				}
				None => transaction.error("ERR_SBOX_NOT_AN_ITEM", turbonone!()),
			}
		});
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn old_addons_destination_still_loads() {
		assert_eq!(serde_json::from_str::<ExtractDestination>(r#""Addons""#).unwrap(), ExtractDestination::Temp);
		let folder = serde_json::from_str::<ExtractDestination>(r#"{ "Directory": "C:/a" }"#).unwrap();
		assert_eq!(folder, ExtractDestination::Directory("C:/a".into()));
	}

	#[test]
	fn bulk_copies_get_their_own_folder() {
		let folder = PathBuf::from("copies");
		assert_eq!(ExtractDestination::Directory(folder.clone()).per_item().folder("hud_42"), folder.join("hud_42"));
		assert_eq!(ExtractDestination::NamedDirectory(folder.clone()).per_item().folder("hud_42"), folder.join("hud_42"));
		assert_eq!(ExtractDestination::Directory(folder.clone()).folder("hud_42"), folder);
	}

	#[test]
	fn opens_only_harmless_files() {
		for file in ["a.png", "a.JPG", "sounds/a.wav", "readme.txt", "metadata.json"] {
			assert!(is_harmless(Path::new(file)), "{file}");
		}
		for file in ["a.exe", "a.png.bat", "a.lnk", "a.csx", "a.html", "a.vmdl_c", "a.svg", "png", "a"] {
			assert!(!is_harmless(Path::new(file)), "{file}");
		}
	}
}

use std::{
	path::{Path, PathBuf},
	sync::{
		atomic::{AtomicU8, Ordering},
		Arc,
	},
};

use parking_lot::{MappedRwLockReadGuard, RwLock, RwLockReadGuard};
use rayon::prelude::*;
use sbox_addon::{InstalledItem, SboxError};
use serde::{ser::SerializeTuple, Serialize};
use steamworks::PublishedFileId;

use crate::{webview::Addon, SBOX_APP_ID};

/// An item on this computer, as the interface sees it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledAddon {
	pub path: PathBuf,
	pub size: u64,
	pub id: Option<PublishedFileId>,
	pub title: Option<String>,
	#[serde(rename = "type")]
	pub kind: Option<String>,
	/// The folder name of a copy.
	pub extracted_name: String,
	#[serde(skip)]
	pub item: InstalledItem,
}

impl InstalledAddon {
	pub fn open(path: &Path) -> Result<InstalledAddon, SboxError> {
		let path = dunce::canonicalize(path).unwrap_or_else(|_| path.to_owned());
		// Steam names the folders after the items
		let id = path.file_name().and_then(|name| name.to_str()?.parse().ok()).filter(|id| *id != 0);
		InstalledAddon::with_id(&path, id.map(PublishedFileId))
	}

	pub fn with_id(path: &Path, id: Option<PublishedFileId>) -> Result<InstalledAddon, SboxError> {
		let item = InstalledItem::open(path)?;
		Ok(InstalledAddon {
			path: item.path.clone(),
			size: item.size,
			id,
			title: item.title.clone(),
			kind: item.kind.clone(),
			extracted_name: item.folder_name(id.map(|id| id.0)),
			item,
		})
	}

	/// Whether this looks like an item, and not like any other folder.
	pub fn is_known(&self) -> bool {
		self.id.is_some() || self.kind.is_some()
	}
}
impl PartialEq for InstalledAddon {
	fn eq(&self, other: &Self) -> bool {
		self.path == other.path
	}
}
impl Eq for InstalledAddon {}
impl PartialOrd for InstalledAddon {
	fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
		Some(self.cmp(other))
	}
}
/// The most recent first.
impl Ord for InstalledAddon {
	fn cmp(&self, other: &Self) -> std::cmp::Ordering {
		let modified = other.item.modified.cmp(&self.item.modified);
		modified.then_with(|| self.path.cmp(&other.path))
	}
}

/// The items in Steam's folder for the game.
fn installed_in(content: &Path) -> Vec<InstalledAddon> {
	let Ok(entries) = content.read_dir() else { return Vec::new() };
	let folders: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
	let mut addons: Vec<_> = folders.par_iter().filter_map(|path| InstalledAddon::open(path).ok()).filter(|addon| addon.id.is_some()).collect();
	addons.sort_unstable();
	addons
}

const NOT_DISCOVERED: u8 = 0;
const DISCOVERING: u8 = 1;
const DISCOVERED: u8 = 2;

#[derive(Debug)]
pub struct GameAddons {
	discovered: AtomicU8,
	addons: RwLock<Vec<Arc<Addon>>>,
}

impl GameAddons {
	pub fn init() -> GameAddons {
		GameAddons {
			discovered: AtomicU8::new(NOT_DISCOVERED),
			addons: RwLock::new(Vec::new()),
		}
	}

	pub fn refresh(&self) {
		self.discovered.store(DISCOVERING, Ordering::Release);

		// <library>/steamapps/common/sbox
		let sbox = app_data!().sbox_dir();
		let Some(steamapps) = sbox.as_deref().and_then(|sbox| sbox.parent()?.parent()) else {
			self.addons.write().clear();
			self.discovered.store(NOT_DISCOVERED, Ordering::Release);
			return;
		};

		let installed = installed_in(&steamapps.join("workshop/content").join(SBOX_APP_ID.0.to_string()));
		println!("Discovered {} addons", installed.len());
		let ids = installed.iter().filter_map(|addon| addon.id).collect();
		let addons: Vec<_> = installed.into_iter().map(|addon| Arc::new(Addon::from(addon))).collect();
		search!().add_bulk(&addons);
		*self.addons.write() = addons;
		self.discovered.store(DISCOVERED, Ordering::Release);

		browse_installed_addons(1); // Download the first page first
		steam!().fetch_workshop_items(ids); // Download the rest in the background too
	}

	pub fn discover_addons(&self) {
		main_thread_forbidden!();

		while self.discovered.load(Ordering::Acquire) == DISCOVERING {
			sleep_ms!(25);
		}
		if self.discovered.load(Ordering::Acquire) == NOT_DISCOVERED {
			self.refresh();
		}
	}

	pub fn get_addons(&self) -> RwLockReadGuard<Vec<Arc<Addon>>> {
		self.discover_addons();
		self.addons.read()
	}
}

#[derive(Debug)]
pub struct InstalledAddonsPage(usize, MappedRwLockReadGuard<'static, [Arc<Addon>]>);
impl Serialize for InstalledAddonsPage {
	fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
	where
		S: serde::Serializer,
	{
		let mut tup = serializer.serialize_tuple(2)?;
		tup.serialize_element(&self.0)?;
		tup.serialize_element(self.1.as_ref())?;
		tup.end()
	}
}

#[tauri::command]
pub fn browse_installed_addons(page: u32) -> InstalledAddonsPage {
	let addons = game_addons!().get_addons();
	let total = addons.len();
	let start = ((page.max(1) - 1) as usize * crate::steam::RESULTS_PER_PAGE).min(total);
	let end = (start + crate::steam::RESULTS_PER_PAGE).min(total);
	steam!().fetch_workshop_items(addons[start..end].iter().filter_map(|addon| addon.installed().id).collect());
	InstalledAddonsPage(total, RwLockReadGuard::map(addons, |addons| &addons[start..end]))
}

#[tauri::command(async)]
pub fn get_installed_addon(path: PathBuf) -> Option<Addon> {
	InstalledAddon::open(&path).ok().map(Addon::from)
}

pub fn free_caches() {
	game_addons!().addons.write().clear();
	game_addons!().discovered.store(NOT_DISCOVERED, Ordering::Release);
}

#[cfg(test)]
mod tests {
	use std::fs;

	use super::*;

	#[test]
	fn lists_workshop_items() {
		let content = tempfile::tempdir().unwrap();
		let write = |path: &str, contents: &str| {
			let path = content.path().join(path);
			fs::create_dir_all(path.parent().unwrap()).unwrap();
			fs::write(path, contents).unwrap();
		};
		write("42/metadata.json", r#"{ "Title": "My HUD", "TypeName": "addon" }"#);
		write("43/something.bin", "?");
		write("temp/metadata.json", "{}");
		write("44", "a file");
		fs::create_dir(content.path().join("45")).unwrap();

		let mut addons = installed_in(content.path());
		addons.sort_by_key(|addon| addon.id.map(|id| id.0));
		let found: Vec<_> = addons.iter().map(|addon| (addon.id.unwrap().0, addon.extracted_name.as_str())).collect();
		assert_eq!(found, [(42, "my_hud_42"), (43, "item_43")]);

		let json = serde_json::to_value(&addons[0]).unwrap();
		assert_eq!((&json["title"], &json["type"], &json["extractedName"]), (&"My HUD".into(), &"addon".into(), &"my_hud_42".into()));
		assert!(installed_in(&content.path().join("missing")).is_empty());
	}
}

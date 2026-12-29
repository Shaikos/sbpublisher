use std::{
	collections::HashSet,
	path::PathBuf,
	sync::{atomic::AtomicBool, mpsc::channel, Arc},
};

use parking_lot::{Condvar, Mutex};
use steamworks::{FileType, ItemState, PublishedFileId, QueryResults, SteamError};

use crate::{
	extract::{extract, ExtractDestination, THREAD_POOL},
	game_addons::InstalledAddon,
	transactions::Transaction,
	SBOX_APP_ID,
};

lazy_static! {
	pub static ref DOWNLOADS: Downloads = Downloads::init();
}

#[derive(Debug)]
pub struct DownloadInner {
	item: PublishedFileId,
	transaction: Transaction,
	sent_total: AtomicBool,
	extract_destination: ExtractDestination,
}
impl std::hash::Hash for DownloadInner {
	fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
		self.item.hash(state);
	}
}
impl Eq for DownloadInner {}
impl PartialEq for DownloadInner {
	fn eq(&self, other: &Self) -> bool {
		self.item == other.item
	}
}
impl std::ops::Deref for DownloadInner {
	type Target = PublishedFileId;
	fn deref(&self) -> &Self::Target {
		&self.item
	}
}
pub type Download = Arc<DownloadInner>;

/// What a pasted id turned out to be.
enum Found {
	Item,
	Collection(Vec<PublishedFileId>),
	WrongGame,
	Missing,
}

/// Shows a download that can't even start.
fn fail(item: PublishedFileId, error: &'static str) {
	let transaction = transaction!();
	webview_emit!("DownloadStarted", transaction.id);
	transaction.data((0, item));
	transaction.error(error, turbonone!());
}

fn identify(ids: Vec<PublishedFileId>) -> Result<Vec<Found>, SteamError> {
	let (sender, answer) = channel();
	steam!()
		.client()
		.ugc()
		.query_items(ids)
		.map_err(|_| SteamError::InvalidParameter)?
		.include_children(true)
		.fetch(move |results: Result<QueryResults<'_>, SteamError>| {
			let found = results.map(|results| {
				let items = results.iter().enumerate();
				items
					.map(|(i, item)| match item {
						None => Found::Missing,
						Some(item) if item.consumer_app_id != Some(SBOX_APP_ID) => Found::WrongGame,
						Some(item) if item.file_type == FileType::Collection => Found::Collection(results.get_children(i as u32).unwrap_or_default()),
						Some(_) => Found::Item,
					})
					.collect()
			});
			// Nobody is listening any more if it fails
			let _ = sender.send(found);
		});
	loop {
		if let Ok(found) = answer.try_recv() {
			return found;
		}
		steam!().run_callbacks();
	}
}

pub struct Downloads {
	pending: Mutex<Vec<Download>>, // TODO consider using VecDeque?
	downloading: Mutex<Vec<Download>>,
	watchdog: Condvar,
}
impl Downloads {
	fn init() -> Self {
		Self {
			pending: Mutex::new(Vec::new()),
			downloading: Mutex::new(Vec::new()),
			watchdog: Condvar::new(),
		}
	}

	fn extract(folder: PathBuf, item: PublishedFileId, destination: ExtractDestination) {
		THREAD_POOL.spawn(move || {
			let transaction = transaction!();
			webview_emit!("ExtractionStarted", (transaction.id, turbonone!(), turbonone!(), Some(item)));
			match InstalledAddon::with_id(&folder, Some(item)) {
				Ok(addon) => {
					transaction.data((addon.title.clone(), addon.size));
					extract(&addon, &destination, &transaction);
				}
				Err(_) => transaction.error("ERR_DOWNLOAD_MISSING", turbonone!()),
			}
		});
	}

	fn push_download(&self, item: PublishedFileId, destination: &ExtractDestination) {
		let ugc = steam!().client().ugc();
		let state = ugc.item_state(item);
		if state.intersects(ItemState::INSTALLED) && !state.intersects(ItemState::NEEDS_UPDATE) {
			match ugc.item_install_info(item) {
				Some(info) => Downloads::extract(info.folder.into(), item, destination.clone()),
				None => fail(item, "ERR_DOWNLOAD_MISSING"),
			}
			return;
		}

		let download = Arc::new(DownloadInner {
			item,
			sent_total: AtomicBool::new(false),
			transaction: transaction!(),
			extract_destination: destination.clone(),
		});
		webview_emit!("DownloadStarted", download.transaction.id);
		download.transaction.data((0, item));
		self.pending.lock().push(download);
	}

	/// Downloads items and the ones in collections, then copies them.
	pub fn download(&self, ids: Vec<PublishedFileId>) {
		let destination = app_data!().settings.read().extract_destination.clone().per_item();
		let mut seen = HashSet::new();
		let mut queue: Vec<_> = ids.into_iter().filter(|id| seen.insert(*id)).collect();

		while !queue.is_empty() {
			let rest = queue.split_off(queue.len().min(super::RESULTS_PER_PAGE));
			let batch = std::mem::replace(&mut queue, rest);

			if !steam!().connected() {
				batch.into_iter().for_each(|item| fail(item, "ERR_STEAM_NOT_CONNECTED"));
				continue;
			}
			let found = match identify(batch.clone()) {
				Ok(found) => found,
				Err(error) => {
					println!("[Steam] Failed to look up {} items: {}", batch.len(), error);
					batch.into_iter().for_each(|item| fail(item, "ERR_DOWNLOAD_FAILED"));
					continue;
				}
			};

			let mut items = Vec::new();
			for (item, found) in batch.into_iter().zip(found) {
				match found {
					Found::Item => items.push(item),
					Found::Collection(children) => queue.extend(children.into_iter().filter(|id| seen.insert(*id))),
					Found::WrongGame => fail(item, "ERR_ITEM_WRONG_GAME"),
					Found::Missing => fail(item, "ERR_ITEM_NOT_FOUND"),
				}
			}
			for item in &items {
				self.push_download(*item, &destination);
			}
			steam!().fetch_workshop_items(items);
			self.start();
		}
	}

	pub fn start(&self) {
		let mut downloading = self.downloading.lock();
		downloading.append(&mut self.pending.lock());

		self.watchdog.notify_one();
	}

	pub(super) fn watchdog() {
		let in_progress: Arc<Mutex<Vec<Arc<DownloadInner>>>> = Arc::new(Mutex::new(vec![]));
		let in_progress_ref = in_progress.clone();
		let _cb = steam!().register_callback(move |result: steamworks::DownloadItemResult| {
			if result.app_id == SBOX_APP_ID {
				let mut in_progress = in_progress_ref.lock();
				if let Ok(pos) = in_progress.binary_search_by_key(&result.published_file_id.0, |download| download.0) {
					let download = in_progress.remove(pos);
					if let Some(error) = result.error {
						dprintln!("ISteamUGC Download ERROR: {:?}", download.item);
						download.transaction.error("ERR_STEAM_ERROR", error);
					} else if let Some(info) = steam!().client().ugc().item_install_info(result.published_file_id) {
						dprintln!("ISteamUGC Download SUCCESS: {:?}", download.item);
						download.transaction.finished(turbonone!());
						Downloads::extract(info.folder.into(), download.item, download.extract_destination.clone());
					} else {
						dprintln!("ISteamUGC Download MISSING: {:?}", download.item);
						download.transaction.error("ERR_DOWNLOAD_MISSING", turbonone!());
					}
				} else {
					dprintln!("ISteamUGC Download ???: {:?}", result.published_file_id);
				}
			}
		});

		loop {
			let downloading = {
				let mut downloading = DOWNLOADS.downloading.lock();
				while downloading.is_empty() {
					DOWNLOADS.watchdog.wait(&mut downloading);
				}
				std::mem::take(&mut *downloading)
			};

			let ugc = steam!().client().ugc();

			{
				let mut in_progress = in_progress.lock();
				in_progress.reserve(downloading.len());

				for download in downloading {
					let pos = match in_progress.binary_search_by_key(&download.item, |x| x.item) {
						Ok(_) => continue,
						Err(pos) => pos,
					};

					if !ugc.download_item(download.item, true) {
						download.transaction.error("ERR_DOWNLOAD_FAILED", turbonone!());
						continue;
					} else {
						dprintln!("Starting ISteamUGC Download for {:?}", download.item);
					}

					in_progress.insert(pos, download);
				}
			}

			loop {
				if let Some(mut in_progress) = in_progress.try_lock() {
					if in_progress.is_empty() {
						break;
					} else {
						let mut i = 0;
						while i < in_progress.len() {
							let download = &in_progress[i];
							if download.transaction.aborted() {
								in_progress.remove(i);
								continue;
							} else if let Some((current, total)) = ugc.item_download_info(download.item) {
								if total > 0 {
									if !download.sent_total.fetch_or(true, std::sync::atomic::Ordering::SeqCst) {
										download.transaction.data((1, total));
									}
									download.transaction.progress(current as f64 / total as f64);
								}
							}
							i += 1;
						}
					}
				}
				steam!().run_callbacks();
			}
		}
	}
}

#[tauri::command(async)]
pub fn workshop_download(ids: Vec<PublishedFileId>) {
	downloads!().download(ids);
}

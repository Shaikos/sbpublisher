use std::{
	fs::File,
	io::BufReader,
	path::{Path, PathBuf},
};

use image::{DynamicImage, GenericImageView, ImageError, ImageFormat};
use sbox_addon::{FileEntry, Manifest, Project, SboxError, Staged, Warning};
use serde::Serialize;
use steamworks::{PublishedFileId, SteamError, UpdateStatus};

use super::{
	item::{self, ItemUpdate, PublishRequest, PublishedAddon},
	Steam,
};
use crate::Transaction;

#[derive(Debug)]
pub enum PublishError {
	Sbox(SboxError),
	NotConnected,
	ItemNotFound,
	ItemNotYours,
	/// The project was already published to this item.
	OtherItem(PublishedFileId),
	TitleTooLong,
	DescriptionTooLong,
	IconTooLarge,
	IconTooSmall,
	IconInvalidFormat,
	IOError(std::io::Error),
	SteamError(SteamError),
	ImageError(ImageError),
}
impl std::fmt::Display for PublishError {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			PublishError::Sbox(error) => write!(f, "{}", error),
			PublishError::NotConnected => write!(f, "ERR_STEAM_NOT_CONNECTED"),
			PublishError::ItemNotFound => write!(f, "ERR_ITEM_NOT_FOUND"),
			PublishError::ItemNotYours => write!(f, "ERR_ITEM_NOT_YOURS"),
			PublishError::OtherItem(id) => write!(f, "ERR_SBOX_OTHER_ITEM:{}", id.0),
			PublishError::TitleTooLong => write!(f, "ERR_TITLE_TOO_LONG"),
			PublishError::DescriptionTooLong => write!(f, "ERR_DESCRIPTION_TOO_LONG"),
			PublishError::IconTooLarge => write!(f, "ERR_ICON_TOO_LARGE"),
			PublishError::IconTooSmall => write!(f, "ERR_ICON_TOO_SMALL"),
			PublishError::IconInvalidFormat => write!(f, "ERR_ICON_INVALID_FORMAT"),
			PublishError::IOError(error) => write!(f, "ERR_PATH_IO_ERROR:{}", error),
			PublishError::SteamError(error) => write!(f, "ERR_STEAM_ERROR:{}", error),
			PublishError::ImageError(error) => write!(f, "ERR_IMAGE_ERROR:{}", error),
		}
	}
}
impl Serialize for PublishError {
	fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
	where
		S: serde::Serializer,
	{
		serializer.serialize_str(&self.to_string())
	}
}
impl From<SboxError> for PublishError {
	fn from(error: SboxError) -> PublishError {
		PublishError::Sbox(error)
	}
}
impl From<SteamError> for PublishError {
	fn from(error: SteamError) -> PublishError {
		PublishError::SteamError(error)
	}
}
impl From<ImageError> for PublishError {
	fn from(error: ImageError) -> PublishError {
		PublishError::ImageError(error)
	}
}
impl From<std::io::Error> for PublishError {
	fn from(error: std::io::Error) -> PublishError {
		PublishError::IOError(error)
	}
}

const WORKSHOP_ICON_MAX_SIZE: u64 = 1048576;
const WORKSHOP_ICON_MIN_SIZE: u64 = 16;
const WORKSHOP_DEFAULT_ICON: &[u8] = include_bytes!("../../../public/img/sbpublisher_default_icon.png");

pub enum WorkshopIcon {
	Custom {
		image: DynamicImage,
		path: PathBuf,
		format: ImageFormat,
		width: u32,
		height: u32,
		upscale: bool,
	},
	Default,
}
impl WorkshopIcon {
	pub fn can_upscale(width: u32, height: u32, format: ImageFormat) -> bool {
		!matches!(format, ImageFormat::Gif) && ((width < 512 || height < 512) || (width != height))
	}
}
impl WorkshopIcon {
	/// Writes the picture to upload in `dir`, unless the user's own file will do.
	fn prepare(self, dir: &Path) -> Result<PathBuf, PublishError> {
		match self {
			WorkshopIcon::Custom {
				path,
				image,
				width,
				height,
				upscale,
				format,
			} => {
				if !upscale || !WorkshopIcon::can_upscale(width, height, format) {
					return Ok(path);
				}
				let upscaled = dir.join(if matches!(format, ImageFormat::Png) { "icon.png" } else { "icon.jpg" });
				image
					.resize_exact(512, 512, image::imageops::FilterType::CatmullRom)
					.save_with_format(&upscaled, format)?;
				// Steam would refuse it
				let too_large = upscaled.metadata()?.len() > WORKSHOP_ICON_MAX_SIZE;
				Ok(if too_large { path } else { upscaled })
			}
			WorkshopIcon::Default => {
				let path = dir.join("icon.png");
				std::fs::write(&path, WORKSHOP_DEFAULT_ICON)?;
				Ok(path)
			}
		}
	}
}
impl WorkshopIcon {
	pub fn new<P: AsRef<Path>>(path: P, upscale: bool) -> Result<WorkshopIcon, PublishError> {
		let path = path.as_ref();

		let len = path.metadata()?.len();
		if len > WORKSHOP_ICON_MAX_SIZE {
			return Err(PublishError::IconTooLarge);
		} else if len < WORKSHOP_ICON_MIN_SIZE {
			return Err(PublishError::IconTooSmall);
		}

		let file_extension = path.extension().and_then(|x| x.to_str()).unwrap_or("jpg").to_ascii_lowercase();
		let image_format = match file_extension.as_str() {
			"png" => ImageFormat::Png,
			"gif" => ImageFormat::Gif,
			"jpeg" | "jpg" => ImageFormat::Jpeg,
			_ => return Err(PublishError::IconInvalidFormat),
		};

		let image = image::load(BufReader::new(File::open(path)?), image_format)?;
		Ok(WorkshopIcon::Custom {
			path: path.to_path_buf(),
			width: image.width(),
			height: image.height(),
			format: image_format,
			upscale,
			image,
		})
	}
}

impl Steam {
	fn require_connection(&self) -> Result<(), PublishError> {
		self.connected().then_some(()).ok_or(PublishError::NotConnected)
	}

	fn fetch_published(&self, id: PublishedFileId) -> Result<PublishedAddon, PublishError> {
		self.require_connection()?;
		item::fetch(&self.client(), id, &|| self.run_callbacks())?.ok_or(PublishError::ItemNotFound)
	}

	/// Returns whether the user has to accept the Workshop's legal agreement.
	fn submit(&self, id: PublishedFileId, update: ItemUpdate, transaction: &Transaction) -> Result<bool, PublishError> {
		let mut shown = None;
		let legal_agreement = item::submit(&self.client(), id, update, &|| self.run_callbacks(), &mut |status, done, total| {
			let status = match status {
				UpdateStatus::Invalid => return,
				UpdateStatus::PreparingConfig => "PUBLISH_PREPARING_CONFIG",
				UpdateStatus::PreparingContent => "PUBLISH_PREPARING_CONTENT",
				UpdateStatus::UploadingContent => "PUBLISH_UPLOADING_CONTENT",
				UpdateStatus::UploadingPreviewFile => "PUBLISH_UPLOADING_PREVIEW_FILE",
				UpdateStatus::CommittingChanges => "PUBLISH_COMMITTING_CHANGES",
			};
			if shown.replace(status) != Some(status) {
				transaction.status(status);
				transaction.progress_reset();
			}
			if total > 0 {
				transaction.progress(done as f64 / total as f64);
			}
		})?;
		Ok(legal_agreement)
	}
}

struct Published {
	id: PublishedFileId,
	legal_agreement: bool,
	/// Whether the project now knows its item.
	link: Result<(), SboxError>,
}

/// Returns `None` when the user cancelled, which they can until the upload starts.
fn publish(request: &PublishRequest, transaction: &Transaction) -> Result<Option<Published>, PublishError> {
	let steam = steam!();
	steam.require_connection()?;
	if request.title.as_ref().is_some_and(|title| title.len() > item::MAX_TITLE) {
		return Err(PublishError::TitleTooLong);
	}
	if request.description.as_ref().is_some_and(|description| description.len() > item::MAX_DESCRIPTION) {
		return Err(PublishError::DescriptionTooLong);
	}

	let mut project = Project::open(&request.path)?;
	let live = request.update_id.map(|id| steam.fetch_published(id)).transpose()?;
	if let Some(live) = &live {
		if !live.mine {
			return Err(PublishError::ItemNotYours);
		}
		if let Some(other) = project.workshop_id().filter(|id| *id != live.id.0) {
			return Err(PublishError::OtherItem(PublishedFileId(other)));
		}
	}

	let mut update = item::plan_update(request, &project, live.as_ref());
	if update.title.as_ref().is_some_and(|title| title.len() > item::MAX_TITLE) {
		return Err(PublishError::TitleTooLong);
	}

	let temp = app_data!().temp_dir().to_owned();
	std::fs::create_dir_all(&temp)?;
	let icon_dir = tempfile::tempdir_in(&temp)?;
	transaction.status("PUBLISH_PROCESSING_ICON");
	let icon = match &request.icon_path {
		Some(path) => Some(WorkshopIcon::new(path, request.upscale)?),
		None => live.is_none().then_some(WorkshopIcon::Default),
	};
	update.preview = icon.map(|icon| icon.prepare(icon_dir.path())).transpose()?;

	transaction.status("PUBLISH_PACKING");
	let manifest = Manifest::build(&project, app_data!().sbox_dir().as_deref())?;
	let metadata = sbox_addon::item_metadata(&project, item::title(request, &project, live.as_ref()));
	let staged = Staged::create(&temp, &manifest, &metadata, |copied| {
		transaction.progress(copied as f64 / manifest.size.max(1) as f64);
		!transaction.aborted()
	})?;
	let Some(staged) = staged.filter(|_| !transaction.aborted()) else { return Ok(None) };
	update.content = Some(staged.path().to_owned());

	// From here on it can't be cancelled, the interface goes by this status
	transaction.status("PUBLISH_STARTING");
	transaction.progress_reset();
	let (id, legal_agreement) = match request.update_id {
		Some(id) => (id, steam.submit(id, update, transaction)?),
		None => {
			let id = item::create(&steam.client(), &|| steam.run_callbacks())?;
			let result = steam.submit(id, update, transaction);
			if result.is_err() {
				// Never leave an empty item behind
				if let Err(error) = item::delete(&steam.client(), id, &|| steam.run_callbacks()) {
					println!("[Steam] Failed to delete the empty item {}: {}", id.0, error);
				}
			}
			(id, result?)
		}
	};
	Ok(Some(Published {
		id,
		legal_agreement,
		link: project.save_workshop_id(id.0),
	}))
}

fn open_legal_agreement() {
	crate::path::open("https://steamcommunity.com/workshop/workshoplegalagreement");
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
	title: String,
	target: String,
	workshop_id: Option<u64>,
	files: Vec<FileEntry>,
	size: u64,
	warnings: Vec<Warning>,
}

/// What would be published from this folder.
#[tauri::command(async)]
pub fn inspect_project(path: PathBuf) -> Result<ProjectInfo, PublishError> {
	let project = Project::open(&path)?;
	let manifest = Manifest::build(&project, app_data!().sbox_dir().as_deref())?;
	Ok(ProjectInfo {
		workshop_id: project.workshop_id(),
		title: project.title,
		target: project.target,
		files: manifest.files,
		size: manifest.size,
		warnings: manifest.warnings,
	})
}

#[tauri::command(async)]
pub fn get_published_addon(id: PublishedFileId) -> Result<PublishedAddon, PublishError> {
	steam!().fetch_published(id)
}

#[tauri::command]
pub fn publish_addon(request: PublishRequest) -> u32 {
	let transaction = transaction!();
	let id = transaction.id;

	rayon::spawn(move || match publish(&request, &transaction) {
		Ok(Some(published)) => {
			app_data!().settings.write().my_workshop_local_paths.insert(published.id, request.path);
			ignore! { app_data!().settings.read().save() };
			app_data!().send();

			if published.legal_agreement {
				open_legal_agreement();
			}
			crate::path::open(format!("https://steamcommunity.com/sharedfiles/filedetails/?id={}", published.id.0));

			if let Err(error) = published.link {
				println!("[Publish] {}", error);
				transaction.error("ERR_SBOX_LINK_NOT_SAVED", published.id.0);
			} else if !transaction.aborted() {
				transaction.finished(turbonone!());
			}
		}
		Ok(None) => {}
		Err(error) => transaction.error(error.to_string(), turbonone!()),
	});

	id
}

/// Replaces an item's icon and nothing else.
#[tauri::command]
pub fn publish_icon(icon_path: PathBuf, upscale: bool, addon_id: PublishedFileId) -> u32 {
	let transaction = transaction!();
	let id = transaction.id;

	let publish = move |transaction: &Transaction| -> Result<bool, PublishError> {
		steam!().require_connection()?;
		transaction.status("PUBLISH_PROCESSING_ICON");
		let temp = app_data!().temp_dir().to_owned();
		std::fs::create_dir_all(&temp)?;
		let dir = tempfile::tempdir_in(&temp)?;
		let preview = WorkshopIcon::new(icon_path, upscale)?.prepare(dir.path())?;
		transaction.status("PUBLISH_STARTING");
		steam!().submit(
			addon_id,
			ItemUpdate {
				preview: Some(preview),
				..Default::default()
			},
			transaction,
		)
	};

	rayon::spawn(move || match publish(&transaction) {
		Ok(legal_agreement) => {
			if legal_agreement {
				open_legal_agreement();
			}
			if !transaction.aborted() {
				transaction.finished(turbonone!());
			}
		}
		Err(error) => transaction.error(error.to_string(), turbonone!()),
	});

	id
}

#[tauri::command]
pub fn verify_icon(path: PathBuf) -> Result<(String, bool), Transaction> {
	WorkshopIcon::new(&path, false)
		.and_then(|icon| {
			let (prefix, can_upscale) = match icon {
				WorkshopIcon::Custom { format, width, height, .. } => (
					format!(
						"data:image/{};base64,",
						match format {
							ImageFormat::Png => "png",
							ImageFormat::Jpeg => "jpeg",
							ImageFormat::Gif => "gif",
							_ => unreachable!(),
						}
					),
					WorkshopIcon::can_upscale(width, height, format),
				),
				_ => unreachable!(),
			};
			let base64 = base64::encode(std::fs::read(path)?);
			Ok((prefix + &base64, can_upscale))
		})
		.map_err(|error| {
			let transaction = transaction!();
			transaction.error(error.to_string(), turbonone!());
			transaction
		})
}

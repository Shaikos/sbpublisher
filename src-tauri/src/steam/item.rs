//! Creating, reading and updating a Workshop item. Needs a Steam client, but nothing else from the application.

use std::{
	path::PathBuf,
	sync::mpsc::{channel, Receiver, TryRecvError},
	time::{Duration, Instant},
};

use sbox_addon::Project;
use serde::{Deserialize, Serialize};
use steamworks::{Client, FileType, PublishedFileId, PublishedFileVisibility, QueryResults, SteamError, UpdateStatus};

use crate::SBOX_APP_ID;

/// Steam's limits in bytes, `k_cchPublishedDocumentTitleMax` and `k_cchPublishedDocumentDescriptionMax`.
/// steamworks panics on longer texts.
pub const MAX_TITLE: usize = 128;
pub const MAX_DESCRIPTION: usize = 7999;

/// How long Steam gets to answer a request.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
/// How long an upload can go without any progress, which also covers Steam being closed.
const STALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Visibility {
	Public,
	FriendsOnly,
	Private,
	Unlisted,
}
impl From<PublishedFileVisibility> for Visibility {
	fn from(visibility: PublishedFileVisibility) -> Self {
		match visibility {
			PublishedFileVisibility::Public => Visibility::Public,
			PublishedFileVisibility::FriendsOnly => Visibility::FriendsOnly,
			PublishedFileVisibility::Private => Visibility::Private,
			PublishedFileVisibility::Unlisted => Visibility::Unlisted,
		}
	}
}
impl From<Visibility> for PublishedFileVisibility {
	fn from(visibility: Visibility) -> Self {
		match visibility {
			Visibility::Public => PublishedFileVisibility::Public,
			Visibility::FriendsOnly => PublishedFileVisibility::FriendsOnly,
			Visibility::Private => PublishedFileVisibility::Private,
			Visibility::Unlisted => PublishedFileVisibility::Unlisted,
		}
	}
}

/// An item as it is online.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishedAddon {
	pub id: PublishedFileId,
	pub title: String,
	pub description: String,
	pub tags: Vec<String>,
	pub visibility: Visibility,
	pub preview_url: Option<String>,
	/// Does the user own it?
	pub mine: bool,
	#[serde(skip)]
	pub metadata: Option<String>,
}

/// What the user asked for. A field is only there when they filled it in or changed it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishRequest {
	pub path: PathBuf,
	pub update_id: Option<PublishedFileId>,
	pub title: Option<String>,
	pub description: Option<String>,
	pub visibility: Option<Visibility>,
	pub icon_path: Option<PathBuf>,
	#[serde(default)]
	pub upscale: bool,
	pub changes: Option<String>,
}

/// What Steam has to change. Anything missing stays as it is online.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemUpdate {
	pub title: Option<String>,
	pub description: Option<String>,
	pub visibility: Option<Visibility>,
	pub preview: Option<PathBuf>,
	pub content: Option<PathBuf>,
	pub metadata: Option<String>,
	pub tags: Option<Vec<String>>,
	pub changes: Option<String>,
}

/// Everything but the files and the icon. `live` is the item being updated, if any.
pub fn plan_update(request: &PublishRequest, project: &Project, live: Option<&PublishedAddon>) -> ItemUpdate {
	let is_new = live.is_none();
	let title = title(request, project, live);
	ItemUpdate {
		title: request.title.clone().or_else(|| is_new.then(|| project.title.clone())),
		description: request.description.clone(),
		visibility: request.visibility.or(is_new.then_some(Visibility::Unlisted)),
		metadata: Some(sbox_addon::steam_metadata(project, title)),
		tags: Some(sbox_addon::tags(project, live.map_or(&[], |live| &live.tags))),
		changes: request.changes.clone(),
		..Default::default()
	}
}

/// The title the item will have online.
pub fn title<'a>(request: &'a PublishRequest, project: &'a Project, live: Option<&'a PublishedAddon>) -> &'a str {
	request.title.as_deref().or(live.map(|live| live.title.as_str())).unwrap_or(&project.title)
}

/// Waits for the answer to a request. `pump` runs Steam's callbacks and sleeps a little.
fn wait<T>(answer: Receiver<Result<T, SteamError>>, pump: &dyn Fn()) -> Result<T, SteamError> {
	let started = Instant::now();
	loop {
		match answer.try_recv() {
			Ok(answer) => return answer,
			Err(TryRecvError::Disconnected) => return Err(SteamError::IOFailure),
			Err(TryRecvError::Empty) if started.elapsed() > ANSWER_TIMEOUT => return Err(SteamError::Timeout),
			Err(TryRecvError::Empty) => pump(),
		}
	}
}

/// Creates an empty item, which nobody else can see until it is updated.
pub fn create(client: &Client, pump: &dyn Fn()) -> Result<PublishedFileId, SteamError> {
	let (sender, answer) = channel();
	client.ugc().create_item(SBOX_APP_ID, FileType::Community, move |result| {
		sender.send(result.map(|(id, _)| id)).ok();
	});
	wait(answer, pump)
}

pub fn delete(client: &Client, id: PublishedFileId, pump: &dyn Fn()) -> Result<(), SteamError> {
	let (sender, answer) = channel();
	client.ugc().delete_item(id, move |result| {
		sender.send(result).ok();
	});
	wait(answer, pump)
}

/// Reads an item, `None` when it does not exist or is not for s&box.
pub fn fetch(client: &Client, id: PublishedFileId, pump: &dyn Fn()) -> Result<Option<PublishedAddon>, SteamError> {
	let me = client.user().steam_id();
	let (sender, answer) = channel();
	client
		.ugc()
		.query_item(id)
		.map_err(|_| SteamError::InvalidParameter)?
		// The short one stops at 255 characters, and editing it would lose the rest
		.set_return_long_description(true)
		.set_return_metadata(true)
		.fetch(move |results: Result<QueryResults<'_>, SteamError>| {
			let item = results.map(|results| {
				let item = results.get(0).filter(|item| item.consumer_app_id == Some(SBOX_APP_ID))?;
				Some(PublishedAddon {
					id: item.published_file_id,
					title: item.title,
					description: item.description,
					tags: item.tags.into_iter().filter(|tag| !tag.is_empty()).collect(),
					visibility: item.visibility.into(),
					preview_url: results.preview_url(0),
					mine: item.owner == me,
					metadata: results.get_metadata(0).map(|metadata| String::from_utf8_lossy(&metadata).into_owned()),
				})
			});
			sender.send(item).ok();
		});
	wait(answer, pump)
}

/// Sends an update and waits for it. Returns whether the user has to accept the Workshop's legal agreement.
///
/// Titles and descriptions must be within [`MAX_TITLE`] and [`MAX_DESCRIPTION`].
pub fn submit(
	client: &Client,
	id: PublishedFileId,
	update: ItemUpdate,
	pump: &dyn Fn(),
	progress: &mut dyn FnMut(UpdateStatus, u64, u64),
) -> Result<bool, SteamError> {
	let clean = |text: String| text.replace('\0', "");

	let mut handle = client.ugc().start_item_update(SBOX_APP_ID, id);
	if let Some(title) = update.title {
		handle = handle.title(&clean(title));
	}
	if let Some(description) = update.description {
		handle = handle.description(&clean(description));
	}
	if let Some(visibility) = update.visibility {
		handle = handle.visibility(visibility.into());
	}
	if let Some(preview) = update.preview {
		handle = handle.preview_path(&preview);
	}
	if let Some(content) = update.content {
		handle = handle.content_path(&content);
	}
	if let Some(metadata) = update.metadata {
		handle = handle.metadata(&clean(metadata));
	}
	if let Some(tags) = update.tags {
		handle = handle.tags(tags, false);
	}

	let (sender, answer) = channel();
	let watch = handle.submit(update.changes.map(clean).as_deref(), move |result| {
		sender.send(result.map(|(_, legal_agreement)| legal_agreement)).ok();
	});

	let mut last = None;
	let mut moved = Instant::now();
	loop {
		match answer.try_recv() {
			Ok(answer) => return answer,
			Err(TryRecvError::Disconnected) => return Err(SteamError::IOFailure),
			Err(TryRecvError::Empty) => {}
		}
		let (status, done, total) = watch.progress();
		// The status has no equality
		let now = (format!("{status:?}"), done, total);
		if last.as_ref() != Some(&now) {
			last = Some(now);
			moved = Instant::now();
			progress(status, done, total);
		} else if moved.elapsed() > STALL_TIMEOUT {
			return Err(SteamError::Timeout);
		}
		pump();
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn project() -> Project {
		Project {
			dir: PathBuf::new(),
			file: PathBuf::new(),
			title: "Project title".to_owned(),
			resources: String::new(),
			include_source_files: false,
			target: "facepunch.sandbox".to_owned(),
			metadata: Default::default(),
		}
	}

	fn live() -> PublishedAddon {
		PublishedAddon {
			id: PublishedFileId(1),
			title: "Online title".to_owned(),
			description: "Online".to_owned(),
			tags: vec!["addon".to_owned(), "target_ident:facepunch.sandbox".to_owned(), "Fun".to_owned()],
			visibility: Visibility::Public,
			preview_url: None,
			mine: true,
			metadata: None,
		}
	}

	#[test]
	fn a_new_item_is_unlisted_and_named_after_the_project() {
		let update = plan_update(&PublishRequest::default(), &project(), None);
		assert_eq!(update.visibility, Some(Visibility::Unlisted));
		assert_eq!(update.title.as_deref(), Some("Project title"));
		assert_eq!(update.description, None);
		assert_eq!(update.tags.unwrap(), ["addon", "target_ident:facepunch.sandbox"]);
		assert!(update.metadata.unwrap().contains("Project title"));
	}

	#[test]
	fn a_new_item_takes_what_the_user_chose() {
		let request = PublishRequest {
			title: Some("Mine".to_owned()),
			description: Some("Text".to_owned()),
			visibility: Some(Visibility::Private),
			..Default::default()
		};
		let update = plan_update(&request, &project(), None);
		assert_eq!(update.visibility, Some(Visibility::Private));
		assert_eq!(update.title.as_deref(), Some("Mine"));
		assert_eq!(update.description.as_deref(), Some("Text"));
		assert!(update.metadata.unwrap().contains("Mine"));
	}

	#[test]
	fn an_update_leaves_the_page_alone() {
		let update = plan_update(&PublishRequest::default(), &project(), Some(&live()));
		let expected = ItemUpdate { metadata: update.metadata.clone(), tags: Some(live().tags), ..Default::default() };
		assert_eq!(update, expected);
		assert!(update.metadata.unwrap().contains("Online title"));
	}

	#[test]
	fn an_update_carries_only_what_changed() {
		let request = PublishRequest { description: Some(String::new()), changes: Some("Fixes".to_owned()), ..Default::default() };
		let update = plan_update(&request, &project(), Some(&live()));
		assert_eq!(update.description.as_deref(), Some(""), "clearing the description is a change");
		assert_eq!(update.changes.as_deref(), Some("Fixes"));
		assert_eq!((update.title, update.visibility), (None, None));
	}

	/// Talks to Steam, but changes nothing: `SBPUBLISHER_ITEM=<id> cargo test -- --ignored reads_an_item`
	#[test]
	#[ignore = "needs Steam and SBPUBLISHER_ITEM"]
	fn reads_an_item() {
		let (client, single) = Client::init_app(SBOX_APP_ID).unwrap();
		let pump = || {
			single.run_callbacks();
			std::thread::sleep(Duration::from_millis(20));
		};
		let id = PublishedFileId(std::env::var("SBPUBLISHER_ITEM").unwrap().parse().unwrap());
		let item = fetch(&client, id, &pump).unwrap().unwrap();
		println!(
			"{:?}: {} characters, tags {:?}, {:?}, mine: {}, metadata: {:?}",
			item.title,
			item.description.chars().count(),
			item.tags,
			item.visibility,
			item.mine,
			item.metadata
		);
		assert!(fetch(&client, PublishedFileId(1), &pump).unwrap().is_none());
	}

	/// Creates a private item on the user's account, updates it, then deletes it, whatever happens in between.
	///
	/// `cargo test -- --ignored --nocapture steam_trial`
	#[test]
	#[ignore = "writes to the user's Steam account, ask first"]
	fn steam_trial() {
		use std::{fs, panic};

		use sbox_addon::{Manifest, Staged};

		let (client, single) = Client::init_app(SBOX_APP_ID).unwrap();
		let pump = || {
			single.run_callbacks();
			std::thread::sleep(Duration::from_millis(20));
		};

		let dir = tempfile::tempdir().unwrap();
		let sbproj = r#"{"Title":"sbpublisher test","Type":"addon","Metadata":{"ParentPackage":"facepunch.sandbox"}}"#;
		fs::write(dir.path().join("test.sbproj"), sbproj).unwrap();
		fs::create_dir(dir.path().join("Assets")).unwrap();
		fs::write(dir.path().join("Assets/one.csx"), "// sbpublisher test").unwrap();
		fs::write(dir.path().join("Assets/two.csx"), "// sbpublisher test").unwrap();
		let icon = dir.path().join("icon.png");
		fs::write(&icon, include_bytes!("../../../public/img/sbpublisher_default_icon.png")).unwrap();
		let project = Project::open(dir.path()).unwrap();

		let send = |id, request: &PublishRequest, live: Option<&PublishedAddon>, preview| {
			let manifest = Manifest::build(&project, None).unwrap();
			let metadata = sbox_addon::item_metadata(&project, title(request, &project, live));
			let staged = Staged::create(dir.path(), &manifest, &metadata, |_| true).unwrap().unwrap();
			let update = ItemUpdate { content: Some(staged.path().to_owned()), preview, ..plan_update(request, &project, live) };
			let mut progress = |status, done, total| {
				println!("  {status:?} {done}/{total}");
			};
			submit(&client, id, update, &pump, &mut progress).unwrap()
		};

		let id = create(&client, &pump).unwrap();
		println!("Created item {}", id.0);
		let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
			let description = "é ".repeat(300).trim().to_owned();
			let request = PublishRequest {
				description: Some(description.clone()),
				visibility: Some(Visibility::Private),
				..Default::default()
			};
			println!("Legal agreement needed: {}", send(id, &request, None, Some(icon.clone())));
			let first = fetch(&client, id, &pump).unwrap().unwrap();
			println!("{first:?}");
			assert_eq!((first.title.as_str(), &first.description), ("sbpublisher test", &description));
			assert_eq!((first.visibility, first.mine), (Visibility::Private, true));
			assert_eq!(first.tags, ["addon", "target_ident:facepunch.sandbox"]);
			assert_eq!(first.metadata, Some(sbox_addon::steam_metadata(&project, "sbpublisher test")));

			fs::write(dir.path().join("Assets/two.csx"), "// sbpublisher test, updated").unwrap();
			let request = PublishRequest { changes: Some("Update".to_owned()), ..Default::default() };
			send(id, &request, Some(&first), None);
			let second = fetch(&client, id, &pump).unwrap().unwrap();
			assert_eq!((second.title, second.description), (first.title, first.description));
			assert_eq!((second.visibility, second.tags, second.metadata), (first.visibility, first.tags, first.metadata));
		}));
		let deleted = delete(&client, id, &pump);
		println!("Deleted item {}: {deleted:?}", id.0);
		if let Err(panic) = result {
			panic::resume_unwind(panic);
		}
		deleted.unwrap();
	}
}

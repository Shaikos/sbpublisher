use serde_json::{json, Map, Value};

use crate::Project;

/// The engine API this item is for, `Sandbox.Engine.Protocol.Api`.
///
/// The game refuses items made for a newer API than its own, never older ones, so this can safely lag behind.
pub const API_VERSION: u32 = 40;

/// Steam cuts longer titles (`k_cchPublishedDocumentTitleMax`). This also keeps the metadata under its own limit,
/// `k_cchDeveloperMetadataMax`.
const MAX_TITLE: usize = 128;
const MAX_TAGS: usize = 32;

/// The item's `metadata.json`.
pub fn item_metadata(project: &Project, title: &str) -> String {
	let mut meta = project.metadata.clone();
	meta.insert("Resources".to_owned(), project.resources.clone().into());
	meta.insert("CodePackageReferences".to_owned(), json!([]));
	serialize(title, &meta)
}

/// What Steam says about the item before it is downloaded.
pub fn steam_metadata(project: &Project, title: &str) -> String {
	let title: String = title.chars().take(MAX_TITLE).collect();
	let mut meta = Map::new();
	meta.insert("ParentPackage".to_owned(), project.target.clone().into());
	serialize(&title, &meta)
}

fn serialize(title: &str, meta: &Map<String, Value>) -> String {
	let metadata = json!({
		"Title": title,
		"WorkshopId": 0,
		"TypeName": "addon",
		"Meta": format!("{:#}", Value::from(meta.clone())),
		"ApiVersion": API_VERSION,
	});
	format!("{metadata:#}")
}

/// The item's tags: the ones it has online, and the ones the game needs to load it.
pub fn tags(project: &Project, live: &[String]) -> Vec<String> {
	let target = format!("target_ident:{}", project.target);
	let same_target = live.iter().any(|tag| tag.eq_ignore_ascii_case(&target));
	let addon_type = project.metadata.get("AddonType").and_then(Value::as_str).filter(|kind| !kind.is_empty());

	let mut tags = vec!["addon".to_owned(), target];
	// `target:` is the Workshop item of the game, which changes with it
	let kept = live.iter().filter(|tag| !tag.is_empty() && (same_target || !tag.to_lowercase().starts_with("target")));
	for tag in addon_type.map(str::to_owned).iter().chain(kept) {
		if tags.len() < MAX_TAGS && !tags.iter().any(|known| known.eq_ignore_ascii_case(tag)) {
			tags.push(tag.clone());
		}
	}
	tags
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::testing::{project, SBPROJ};

	fn open(sbproj: &str) -> Project {
		Project::open(project(sbproj, &[]).path()).unwrap()
	}

	fn parse(metadata: &str) -> (Value, Value) {
		let metadata: Value = serde_json::from_str(metadata).unwrap();
		let meta = serde_json::from_str(metadata["Meta"].as_str().unwrap()).unwrap();
		(metadata, meta)
	}

	#[test]
	fn describes_the_addon_like_the_editor() {
		let (metadata, meta) = parse(&item_metadata(&open(SBPROJ), "Title"));
		let keys: Vec<_> = metadata.as_object().unwrap().keys().collect();
		assert_eq!(keys, ["Title", "WorkshopId", "TypeName", "Meta", "ApiVersion"]);
		assert_eq!(metadata["Title"], "Title");
		assert_eq!(metadata["WorkshopId"], 0);
		assert_eq!(metadata["TypeName"], "addon");
		assert_eq!(metadata["ApiVersion"], 40);
		assert_eq!(
			meta,
			json!({
				"StartupScene": "scenes/main.scene",
				"ParentPackage": "facepunch.sandbox",
				"Resources": "/myaddon/*",
				"CodePackageReferences": []
			})
		);
	}

	#[test]
	fn steam_only_gets_the_target() {
		let (metadata, meta) = parse(&steam_metadata(&open(SBPROJ), "Title"));
		assert_eq!(metadata["TypeName"], "addon");
		assert_eq!(meta, json!({ "ParentPackage": "facepunch.sandbox" }));
	}

	#[test]
	fn steam_metadata_always_fits() {
		assert!(steam_metadata(&open(SBPROJ), &"é\"".repeat(5000)).len() < 5000);
	}

	#[test]
	fn tags_make_the_addon_loadable() {
		assert_eq!(tags(&open(SBPROJ), &[]), ["addon", "target_ident:facepunch.sandbox"]);
	}

	#[test]
	fn tags_keep_what_is_online() {
		let live = ["Addon", "Fun", "target_ident:other.game", "target:123"].map(String::from);
		assert_eq!(tags(&open(SBPROJ), &live), ["addon", "target_ident:facepunch.sandbox", "Fun"]);

		let live = ["target_ident:facepunch.sandbox", "addon", "target:123", "Fun"].map(String::from);
		assert_eq!(tags(&open(SBPROJ), &live), ["addon", "target_ident:facepunch.sandbox", "target:123", "Fun"]);
	}

	#[test]
	fn tags_include_the_addon_type() {
		let sbproj = SBPROJ.replace(r#""StartupScene""#, r#""AddonType": "Weapon", "StartupScene""#);
		assert_eq!(tags(&open(&sbproj), &[]), ["addon", "target_ident:facepunch.sandbox", "Weapon"]);
	}

	#[test]
	fn tags_skip_empty_ones() {
		assert_eq!(tags(&open(SBPROJ), &[String::new()]).len(), 2);
	}

	#[test]
	fn steam_takes_at_most_32_tags() {
		let live: Vec<_> = (0..40).map(|i| format!("tag{i}")).collect();
		let tags = tags(&open(SBPROJ), &live);
		assert_eq!(tags.len(), 32);
		assert_eq!(tags[..2], ["addon", "target_ident:facepunch.sandbox"]);
	}
}

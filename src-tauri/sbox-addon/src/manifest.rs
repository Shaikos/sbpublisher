use std::{
	collections::{BTreeMap, HashSet},
	fs,
	path::{Path, PathBuf},
	time::{Duration, SystemTime},
};

use serde::Serialize;
use walkdir::WalkDir;

use crate::{
	compiled::references,
	rules::{loose_file_allowed, Rules},
	Project, SboxError,
};

/// Files above this size are worth a second look.
const LARGE_FILE: u64 = 100 * 1024 * 1024;

/// Written by us at the root of the item, see [`crate::item_metadata`].
pub(crate) const METADATA_FILE: &str = "metadata.json";

/// Where the game keeps the content every project can use.
const ENGINE_CONTENT: [&str; 4] = ["core", "addons/citizen/Assets", "addons/content/Assets", "addons/base/Assets"];

/// Where the editor keeps what it generated or downloaded for a project. Only what assets refer to ships.
const PROJECT_CACHES: [&str; 2] = [".sbox/transient", ".sbox/cloud"];

/// Sources that are useless without their compiled file.
const COMPILED_SOURCES: [&str; 12] =
	["scene", "prefab", "vmat", "vmdl", "vtex", "vpcf", "vanmgrph", "sound", "decal", "surface", "shader", "shdrgrph"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileEntry {
	/// Where it goes in the Workshop item: forward slashes, lower case.
	pub path: String,
	#[serde(skip)]
	pub source: PathBuf,
	pub size: u64,
}

/// Something the user should know before publishing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Warning {
	/// The source changed after it was compiled.
	Stale { path: String },
	/// A source without its compiled file, which is left out.
	NotCompiled { path: String },
	/// Neither the project nor the game has it.
	MissingReference { path: String, owner: String },
	Large { path: String, size: u64 },
}

/// What publishing a project uploads.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Manifest {
	pub files: Vec<FileEntry>,
	pub warnings: Vec<Warning>,
	pub size: u64,
}

impl Manifest {
	/// `engine` is the s&box install, used to tell a missing file from one the game provides.
	pub fn build(project: &Project, engine: Option<&Path>) -> Result<Manifest, SboxError> {
		let assets = Asset::find(&project.assets())?;
		let rules = Rules::parse(&project.resources);

		let mut files = BTreeMap::new();
		let mut warnings = Vec::new();
		for (path, asset) in &assets {
			if path == METADATA_FILE {
				continue;
			}
			let compiled = assets.get(&format!("{path}_c"));
			if let Some(compiled) = compiled {
				if asset.modified > compiled.modified + CLOCK_PRECISION {
					warnings.push(Warning::Stale { path: path.clone() });
				}
			}
			let needs_compiling = compiled.is_none() && COMPILED_SOURCES.contains(&extension(path));
			if needs_compiling {
				warnings.push(Warning::NotCompiled { path: path.clone() });
			}

			let ships = if path.ends_with("_c") || path.ends_with(".csx") {
				true
			} else if compiled.is_some() {
				project.include_source_files && loose_file_allowed(path, true)
			} else {
				!needs_compiling && asset.size > 0 && rules.matches(path) && loose_file_allowed(path, project.include_source_files)
			};
			if ships {
				files.insert(path.clone(), FileEntry { path: path.clone(), source: asset.source.clone(), size: asset.size });
			}
		}

		add_references(project, engine, &mut files, &mut warnings)?;

		if files.is_empty() {
			return Err(SboxError::NoFiles);
		}
		let files: Vec<_> = files.into_values().collect();
		warnings.extend(files.iter().filter(|file| file.size > LARGE_FILE).map(|file| Warning::Large { path: file.path.clone(), size: file.size }));
		Ok(Manifest { size: files.iter().map(|file| file.size).sum(), files, warnings })
	}
}

/// File systems and archives round modification times.
const CLOCK_PRECISION: Duration = Duration::from_secs(2);

struct Asset {
	source: PathBuf,
	size: u64,
	modified: SystemTime,
}

impl Asset {
	/// Every visible file below `root`, by lower case path. Links are not followed.
	fn find(root: &Path) -> Result<BTreeMap<String, Asset>, SboxError> {
		let mut assets = BTreeMap::new();
		if !root.is_dir() {
			return Ok(assets);
		}
		let visible = |entry: &walkdir::DirEntry| entry.depth() == 0 || !entry.file_name().to_string_lossy().starts_with('.');
		for entry in WalkDir::new(root).into_iter().filter_entry(visible) {
			let entry = entry.map_err(|error| SboxError::Io(error.to_string()))?;
			if !entry.file_type().is_file() {
				continue;
			}
			let relative = entry.path().strip_prefix(root).unwrap_or(entry.path());
			let path = relative.to_str().ok_or_else(|| SboxError::io(relative, "invalid name"))?.replace('\\', "/").to_lowercase();
			let metadata = entry.metadata().map_err(|error| SboxError::io(entry.path(), error))?;
			let asset = Asset {
				size: metadata.len(),
				modified: metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
				source: entry.into_path(),
			};
			if assets.insert(path.clone(), asset).is_some() {
				return Err(SboxError::DuplicatePath(path));
			}
		}
		Ok(assets)
	}
}

/// Adds what the compiled files refer to, and what those refer to in turn.
fn add_references(
	project: &Project,
	engine: Option<&Path>,
	files: &mut BTreeMap<String, FileEntry>,
	warnings: &mut Vec<Warning>,
) -> Result<(), SboxError> {
	let mut queue: Vec<_> = files.values().cloned().collect();
	let mut seen = HashSet::new();
	while let Some(file) = queue.pop() {
		// Textures and sounds are the bulk of an addon and refer to nothing
		if !file.path.ends_with("_c") || matches!(extension(&file.path), "vtex_c" | "vsnd_c") {
			continue;
		}
		let data = fs::read(&file.source).map_err(|error| SboxError::io(&file.source, error))?;
		for reference in references(&data) {
			let reference = reference.replace('\\', "/").trim_start_matches('/').to_owned();
			let inside = reference.split('/').all(|part| !matches!(part, "" | "." | "..") && !part.contains(':'));
			if !inside || !seen.insert(reference.clone()) {
				continue;
			}
			let path = if reference.ends_with(".csx") { reference.clone() } else { format!("{reference}_c") };
			if files.contains_key(&path) {
				continue;
			}
			if let Some(source) = PROJECT_CACHES.iter().map(|cache| project.dir.join(cache).join(&path)).find(|source| source.is_file()) {
				let size = fs::metadata(&source).map_err(|error| SboxError::io(&source, error))?.len();
				let found = FileEntry { path: path.clone(), source, size };
				queue.push(found.clone());
				files.insert(path, found);
			} else if engine.is_some_and(|engine| !ENGINE_CONTENT.iter().any(|content| engine.join(content).join(&path).is_file())) {
				warnings.push(Warning::MissingReference { path: reference, owner: file.path.clone() });
			}
		}
	}
	Ok(())
}

fn extension(path: &str) -> &str {
	path.rsplit_once('.').map_or("", |(_, extension)| extension)
}

#[cfg(test)]
mod tests {
	use std::{
		fs::{self, File},
		time::{Duration, SystemTime},
	};

	use super::*;
	use crate::testing::{compiled, project, write, SBPROJ};

	fn build(files: &[(&str, &[u8])]) -> Result<Manifest, SboxError> {
		let dir = project(SBPROJ, files);
		Manifest::build(&Project::open(dir.path())?, None)
	}

	fn paths(manifest: &Manifest) -> Vec<&str> {
		manifest.files.iter().map(|file| file.path.as_str()).collect()
	}

	#[test]
	fn ships_scripts_compiled_assets_and_matched_files() {
		let manifest = build(&[
			("Assets/other/main.csx", b"12"),
			("Assets/other/main.csx.meta", b"{}"),
			("Assets/other/style.scss", b"no rule matches it"),
			("Assets/myaddon/style.scss", b"123"),
			("Assets/myaddon/empty.txt", b""),
			("Assets/myaddon/icon.png", b"1"),
			("Assets/myaddon/icon.vtex_c", b"1"),
			("Assets/myaddon/thing.prefab", b"{}"),
			("Assets/myaddon/thing.prefab_c", b"1"),
			("Assets/scenes/main.scene", b"{}"),
			("Assets/scenes/main.scene_c", b"1"),
			("Assets/scenes/main.scene_d", b"1"),
			("Assets/.hidden/a.csx", b"1"),
			("docs/a.csx", b"outside Assets"),
		])
		.unwrap();
		assert_eq!(
			paths(&manifest),
			[
				"myaddon/icon.png",
				"myaddon/icon.vtex_c",
				"myaddon/style.scss",
				"myaddon/thing.prefab_c",
				"other/main.csx",
				"scenes/main.scene_c",
			]
		);
		assert_eq!(manifest.size, 9);
		assert_eq!(manifest.warnings, []);
	}

	#[test]
	fn includes_sources_when_the_project_says_so() {
		let dir = project(
			&SBPROJ.replace(r#""IncludeSourceFiles": false"#, r#""IncludeSourceFiles": true"#),
			&[("Assets/myaddon/thing.prefab", b"{}"), ("Assets/myaddon/thing.prefab_c", b"1")],
		);
		let manifest = Manifest::build(&Project::open(dir.path()).unwrap(), None).unwrap();
		assert_eq!(paths(&manifest), ["myaddon/thing.prefab", "myaddon/thing.prefab_c"]);
	}

	#[test]
	fn follows_references_outside_assets() {
		let manifest = build(&[
			("Assets/models/a.vmdl_c", &compiled(&["materials/a.vmat", "materials/shared.vmat"])),
			("Assets/materials/a.vmat_c", &compiled(&["materials/a_png_1.generated.vtex"])),
			("Assets/materials/shared.vmat_c", b"the project's own"),
			(".sbox/transient/materials/a_png_1.generated.vtex_c", b"1"),
			(".sbox/transient/materials/unused.generated.vtex_c", b"1"),
			(".sbox/cloud/materials/shared.vmat_c", b"cloud"),
		])
		.unwrap();
		assert_eq!(
			paths(&manifest),
			["materials/a.vmat_c", "materials/a_png_1.generated.vtex_c", "materials/shared.vmat_c", "models/a.vmdl_c"]
		);
		assert!(manifest.files[2].source.ends_with("Assets/materials/shared.vmat_c"));
	}

	#[test]
	fn follows_references_through_cloud_assets() {
		let manifest = build(&[
			("Assets/a.prefab_c", &compiled(&["models/tree.vmdl"])),
			(".sbox/cloud/models/tree.vmdl_c", &compiled(&["materials/bark.vmat"])),
			(".sbox/cloud/materials/bark.vmat_c", &compiled(&["models/tree.vmdl"])),
		])
		.unwrap();
		assert_eq!(paths(&manifest), ["a.prefab_c", "materials/bark.vmat_c", "models/tree.vmdl_c"]);
	}

	#[test]
	fn reports_references_nobody_has() {
		let dir = project(
			SBPROJ,
			&[("Assets/a.prefab_c", &compiled(&["models/dev/box.vmdl", "models/lost.vmdl", "../../secret.txt"]))],
		);
		let engine = tempfile::tempdir().unwrap();
		write(engine.path(), "core/models/dev/box.vmdl_c", b"1");
		let opened = Project::open(dir.path()).unwrap();

		let manifest = Manifest::build(&opened, Some(engine.path())).unwrap();
		assert_eq!(paths(&manifest), ["a.prefab_c"]);
		assert_eq!(
			manifest.warnings,
			[Warning::MissingReference { path: "models/lost.vmdl".into(), owner: "a.prefab_c".into() }]
		);
		assert_eq!(Manifest::build(&opened, None).unwrap().warnings, []);
	}

	#[test]
	fn paths_are_lower_case() {
		let manifest = build(&[("Assets/Upper/Case.csx", b"1")]).unwrap();
		assert_eq!(paths(&manifest), ["upper/case.csx"]);
	}

	#[test]
	fn warns_about_stale_and_uncompiled_assets() {
		let dir = project(
			SBPROJ,
			&[
				("Assets/a.vmat", b"1"),
				("Assets/a.vmat_c", b"1"),
				("Assets/b.vmat", b"1"),
				("Assets/b.vmat_c", b"1"),
				("Assets/myaddon/c.vmat", b"1"),
			],
		);
		let old = SystemTime::now() - Duration::from_secs(3600);
		File::options().write(true).open(dir.path().join("Assets/a.vmat_c")).unwrap().set_modified(old).unwrap();
		let manifest = Manifest::build(&Project::open(dir.path()).unwrap(), None).unwrap();
		assert_eq!(paths(&manifest), ["a.vmat_c", "b.vmat_c"]);
		assert_eq!(
			manifest.warnings,
			[Warning::Stale { path: "a.vmat".into() }, Warning::NotCompiled { path: "myaddon/c.vmat".into() }]
		);
	}

	#[test]
	fn warns_about_large_files() {
		let dir = project(SBPROJ, &[]);
		let path = dir.path().join("Assets/big.vsnd_c");
		File::create(path).unwrap().set_len(LARGE_FILE + 1).unwrap();
		let manifest = Manifest::build(&Project::open(dir.path()).unwrap(), None).unwrap();
		assert_eq!(manifest.warnings, [Warning::Large { path: "big.vsnd_c".into(), size: LARGE_FILE + 1 }]);
	}

	#[test]
	fn refuses_an_empty_addon() {
		assert_eq!(build(&[("Assets/a.txt", b"1")]).unwrap_err(), SboxError::NoFiles);
		let dir = project(SBPROJ, &[]);
		fs::remove_dir(dir.path().join("Assets")).unwrap();
		assert_eq!(Manifest::build(&Project::open(dir.path()).unwrap(), None).unwrap_err(), SboxError::NoFiles);
	}

	#[test]
	fn reads_its_own_metadata_name_as_reserved() {
		// metadata.json is generated, an asset must not take its place
		let manifest = build(&[("Assets/a.csx", b"1"), ("Assets/metadata.json", b"{}")]);
		assert_eq!(paths(&manifest.unwrap()), ["a.csx"]);
		let dir = project(&SBPROJ.replace("/myaddon/*", "*"), &[("Assets/a.csx", b"1"), ("Assets/metadata.json", b"{}")]);
		assert_eq!(paths(&Manifest::build(&Project::open(dir.path()).unwrap(), None).unwrap()), ["a.csx"]);
	}
}

use std::{
	fs,
	io::Write,
	path::{Path, PathBuf},
};

use serde_json::{Map, Value};

use crate::SboxError;

const BOM: &str = "\u{feff}";
const WORKSHOP_ID: &str = "WorkshopId";

/// An addon's `.sbproj`.
#[derive(Debug, Clone)]
pub struct Project {
	pub dir: PathBuf,
	pub file: PathBuf,
	pub title: String,
	/// One wildcard per line, see [`crate::rules::Rules`].
	pub resources: String,
	pub include_source_files: bool,
	/// The game this addon is for, `org.ident` in lower case.
	pub target: String,
	pub metadata: Map<String, Value>,
}

impl Project {
	/// Opens the project in this folder, refusing the ones only the editor can publish.
	pub fn open(dir: &Path) -> Result<Project, SboxError> {
		let file = find_project(dir)?;
		let (config, _) = read(&file)?;
		let text = |key: &str| config.get(key).and_then(Value::as_str).unwrap_or_default();
		let flag = |key: &str| config.get(key).and_then(Value::as_bool).unwrap_or_default();

		if text("Type") != "addon" {
			return Err(SboxError::UnsupportedType(text("Type").to_owned()));
		}
		if flag("IsStandaloneOnly") {
			return Err(SboxError::StandaloneOnly);
		}
		if flag("PublishUsedAssetsOnly") {
			return Err(SboxError::ReferencedOnly);
		}
		let title = text("Title").trim();
		if title.is_empty() {
			return Err(SboxError::InvalidProject("Title".to_owned()));
		}

		let metadata = config.get("Metadata").and_then(Value::as_object).cloned().unwrap_or_default();
		let target = metadata.get("ParentPackage").and_then(Value::as_str).and_then(parse_ident).ok_or(SboxError::MissingTarget)?;

		Ok(Project {
			dir: dir.to_owned(),
			title: title.to_owned(),
			resources: text("Resources").to_owned(),
			include_source_files: flag("IncludeSourceFiles"),
			target,
			metadata,
			file,
		})
	}

	pub fn assets(&self) -> PathBuf {
		self.dir.join("Assets")
	}

	/// The Workshop item this was last published to, by us or by the editor.
	pub fn workshop_id(&self) -> Option<u64> {
		self.metadata.get(WORKSHOP_ID).and_then(Value::as_u64).filter(|id| *id != 0)
	}

	/// Remembers the Workshop item where the editor looks for it.
	pub fn save_workshop_id(&mut self, id: u64) -> Result<(), SboxError> {
		// Read it again, the editor may have saved it during the upload
		let (mut config, source) = read(&self.file)?;
		let metadata = config.entry("Metadata").or_insert_with(|| Value::Object(Map::new()));
		let metadata = metadata.as_object_mut().ok_or_else(|| SboxError::InvalidProject("Metadata".to_owned()))?;
		if metadata.get(WORKSHOP_ID).and_then(Value::as_u64) != Some(id) {
			metadata.insert(WORKSHOP_ID.to_owned(), id.into());

			let mut text = serde_json::to_string_pretty(&config).map_err(|error| SboxError::io(&self.file, error))?;
			if source.ends_with('\n') {
				text.push('\n');
			}
			if source.contains("\r\n") {
				text = text.replace('\n', "\r\n");
			}
			if source.starts_with(BOM) {
				text.insert_str(0, BOM);
			}
			replace(&self.file, &text).map_err(|error| SboxError::io(&self.file, error))?;
		}
		self.metadata.insert(WORKSHOP_ID.to_owned(), id.into());
		Ok(())
	}
}

fn find_project(dir: &Path) -> Result<PathBuf, SboxError> {
	let mut projects = fs::read_dir(dir)
		.map_err(|_| SboxError::NoProject)?
		.flatten()
		.map(|entry| entry.path())
		.filter(|path| path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("sbproj")) && path.is_file());
	let project = projects.next().ok_or(SboxError::NoProject)?;
	match projects.next() {
		Some(_) => Err(SboxError::MultipleProjects),
		None => Ok(project),
	}
}

/// The project's settings, and its text as it is on disk.
fn read(file: &Path) -> Result<(Map<String, Value>, String), SboxError> {
	let source = fs::read_to_string(file).map_err(|error| SboxError::io(file, error))?;
	let config = serde_json::from_str(source.trim_start_matches(BOM)).map_err(|error| SboxError::InvalidProject(error.to_string()))?;
	Ok((config, source))
}

/// Never leaves a half written project behind.
fn replace(file: &Path, text: &str) -> std::io::Result<()> {
	if fs::metadata(file)?.permissions().readonly() {
		return Err(std::io::ErrorKind::PermissionDenied.into());
	}
	let mut temporary = tempfile::NamedTempFile::new_in(file.parent().unwrap_or(Path::new(".")))?;
	temporary.write_all(text.as_bytes())?;
	temporary.as_file().sync_all()?;
	temporary.persist(file)?;
	Ok(())
}

/// `Org.Ident#version` as `org.ident`.
fn parse_ident(ident: &str) -> Option<String> {
	let (org, name) = ident.split('#').next()?.trim().split_once('.')?;
	let valid = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
	(valid(org) && valid(name)).then(|| format!("{org}.{name}").to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
	use std::fs;

	use super::*;
	use crate::testing::{project, SBPROJ};

	fn open(sbproj: &str) -> Result<Project, SboxError> {
		Project::open(project(sbproj, &[]).path())
	}

	#[test]
	fn opens_an_addon() {
		let project = open(&SBPROJ.replace("facepunch.sandbox", "Facepunch.Sandbox#123")).unwrap();
		assert_eq!(project.title, "My Addon");
		assert_eq!(project.resources, "/myaddon/*");
		assert_eq!(project.target, "facepunch.sandbox");
		assert_eq!(project.workshop_id(), None);
		assert!(!project.include_source_files);
	}

	#[test]
	fn reads_a_bom() {
		assert_eq!(open(&format!("\u{feff}{SBPROJ}")).unwrap().title, "My Addon");
	}

	#[test]
	fn refuses_what_it_cannot_publish() {
		let error = |from: &str, to: &str| {
			assert!(SBPROJ.contains(from));
			open(&SBPROJ.replace(from, to)).unwrap_err()
		};
		assert_eq!(error(r#""Type": "addon""#, r#""Type": "game""#), SboxError::UnsupportedType("game".into()));
		assert_eq!(error("facepunch.sandbox", ""), SboxError::MissingTarget);
		assert_eq!(error("facepunch.sandbox", "sandbox"), SboxError::MissingTarget);
		assert_eq!(error(r#""ParentPackage""#, r#""Other""#), SboxError::MissingTarget);
		assert_eq!(error(r#""IsStandaloneOnly": false"#, r#""IsStandaloneOnly": true"#), SboxError::StandaloneOnly);
		assert_eq!(error(r#""PublishUsedAssetsOnly": false"#, r#""PublishUsedAssetsOnly": true"#), SboxError::ReferencedOnly);
		assert!(matches!(error("{\n", "{{\n"), SboxError::InvalidProject(_)));
		assert!(matches!(error(r#""My Addon""#, r#""  ""#), SboxError::InvalidProject(_)));
	}

	#[test]
	fn needs_exactly_one_project_in_the_folder() {
		let dir = project(SBPROJ, &[]);
		assert_eq!(Project::open(&dir.path().join("Assets")).unwrap_err(), SboxError::NoProject);
		assert_eq!(Project::open(&dir.path().join("missing")).unwrap_err(), SboxError::NoProject);
		fs::write(dir.path().join("other.sbproj"), SBPROJ).unwrap();
		assert_eq!(Project::open(dir.path()).unwrap_err(), SboxError::MultipleProjects);
	}

	#[test]
	fn saving_the_id_keeps_everything_else() {
		let source = format!("\u{feff}{}", SBPROJ.replace("My Addon", "Éditeur d'été").replace('\n', "\r\n"));
		let dir = project(&source, &[]);
		let mut opened = Project::open(dir.path()).unwrap();
		opened.save_workshop_id(3865509639).unwrap();
		assert_eq!(opened.workshop_id(), Some(3865509639));

		let expected = source.replace(
			"\"ParentPackage\": \"facepunch.sandbox\"\r\n",
			"\"ParentPackage\": \"facepunch.sandbox\",\r\n    \"WorkshopId\": 3865509639\r\n",
		);
		assert_eq!(fs::read_to_string(&opened.file).unwrap(), expected);
		assert_eq!(Project::open(dir.path()).unwrap().workshop_id(), Some(3865509639));
		assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2, "a temporary file was left behind");
	}

	#[test]
	fn saving_the_id_keeps_numbers_exact() {
		let source = SBPROJ.replace(r#""Schema": 1"#, r#""Schema": 39.430133835633676"#);
		let dir = project(&source, &[]);
		let mut opened = Project::open(dir.path()).unwrap();
		opened.save_workshop_id(7).unwrap();
		let saved = fs::read_to_string(&opened.file).unwrap();
		assert!(saved.contains("39.430133835633676,"), "{saved}");
	}

	#[test]
	fn saving_the_same_id_does_not_write() {
		// Compact, so any rewrite would change it
		let source = r#"{"Title":"A","Type":"addon","Metadata":{"ParentPackage":"a.b","WorkshopId":7}}"#;
		let dir = project(source, &[]);
		let mut opened = Project::open(dir.path()).unwrap();
		opened.save_workshop_id(7).unwrap();
		assert_eq!(fs::read_to_string(&opened.file).unwrap(), source);
	}
}

/// The project's Resource Files: one wildcard per line, `*` crossing folders and `?` being one character.
///
/// The editor only gives `!` and `#` a meaning when `PublishUsedAssetsOnly` is on, and we refuse those projects.
pub struct Rules(Vec<Vec<char>>);

impl Rules {
	pub fn parse(script: &str) -> Rules {
		let lines = script.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with("//"));
		Rules(lines.map(normalize).collect())
	}

	pub fn matches(&self, relative: &str) -> bool {
		let path = normalize(relative);
		self.0.iter().any(|pattern| wildcard(pattern, &path))
	}
}

/// Forward slashes with a leading one, in lower case.
fn normalize(path: &str) -> Vec<char> {
	let leading = (!path.starts_with(['/', '\\'])).then_some('/');
	leading.into_iter().chain(path.chars().flat_map(char::to_lowercase).map(|c| if c == '\\' { '/' } else { c })).collect()
}

fn wildcard(pattern: &[char], text: &[char]) -> bool {
	let (mut p, mut t) = (0, 0);
	// Where to resume when the last star has to take one more character
	let mut star = None;
	while t < text.len() {
		match pattern.get(p) {
			Some('*') => {
				star = Some((p + 1, t));
				p += 1;
			}
			Some(c) if *c == '?' || *c == text[t] => {
				p += 1;
				t += 1;
			}
			_ => {
				let Some((after, taken)) = star else { return false };
				star = Some((after, taken + 1));
				p = after;
				t = taken + 1;
			}
		}
	}
	pattern[p..].iter().all(|c| *c == '*')
}

/// Can a file matched by a rule ship? Never tools, hidden files or, unless asked for, sources.
pub fn loose_file_allowed(relative: &str, allow_sources: bool) -> bool {
	const NEVER: [&str; 7] = [".dll", ".exe", ".csproj", ".sln", ".user", ".slnx", ".pdb"];
	const NEVER_INSIDE: [&str; 4] = ["/obj/", "/.", "_bakeresourcecache", "launchsettings.json"];
	const SOURCES: [&str; 5] = [".cs", ".razor", ".fbx", ".meta", ".sbproj"];

	let path: String = normalize(relative).into_iter().collect();
	!NEVER.iter().any(|extension| path.ends_with(extension))
		&& !NEVER_INSIDE.iter().any(|part| path.contains(part))
		&& (allow_sources || !SOURCES.iter().any(|extension| path.ends_with(extension)))
}

#[cfg(test)]
mod tests {
	use super::*;

	fn matches(script: &str, path: &str) -> bool {
		Rules::parse(script).matches(path)
	}

	#[test]
	fn wildcards_match_like_the_editor() {
		assert!(matches("/sadmin/*", "sadmin/core.csx"));
		assert!(matches("/sadmin/*", "sadmin/lang/fr.csx"));
		assert!(matches("sadmin/*", "/sadmin/core.csx"));
		assert!(matches("sadmin\\*", "sadmin\\core.csx"));
		assert!(matches("SADMIN/*.CSX", "sadmin/core.csx"));
		assert!(matches("a/?.txt", "a/b.txt"));
		assert!(matches("é/*", "É/b.txt"));
		assert!(matches("*.json", "deep/down/data.json"));
		assert!(matches("a*b*c", "/axxbxxbc") && !matches("a*b*c", "/axxbxxb"));
		assert!(!matches("/sadmin/*", "other/a.csx"));
		assert!(!matches("sadmin", "sadmin/core.csx"));
		assert!(!matches("a/?.txt", "a/bc.txt"));
		assert!(!matches("a/b.txt", "a/bxtxt"));
	}

	#[test]
	fn skips_blank_lines_and_comments() {
		assert!(!matches("", "a"));
		assert!(!matches("\n  \r\n// *\n", "a"));
		assert!(matches("// comment\r\n  a/*  \r\n", "a/b"));
	}

	#[test]
	fn exclamation_marks_are_literal() {
		assert!(!matches("a/*\n!a/b", "c"));
		assert!(matches("a/*\n!a/b", "a/b"));
	}

	#[test]
	fn a_long_pattern_is_fast() {
		let start = std::time::Instant::now();
		assert!(!matches(&"*a".repeat(40), &"a".repeat(39).repeat(6).replace("aaa", "ab_")));
		assert!(start.elapsed().as_millis() < 200);
	}

	#[test]
	fn tools_and_hidden_files_never_ship() {
		for path in [
			"a.dll", "a.EXE", "a.csproj", "a.sln", "a.slnx", "a.user", "a.pdb", "a/.git/x", ".hidden", "a/obj/x", "x_bakeresourcecache.vpk",
			"Properties/launchSettings.json",
		] {
			assert!(!loose_file_allowed(path, true), "{path}");
		}
	}

	#[test]
	fn sources_ship_only_when_asked() {
		for path in ["a.cs", "a.razor", "a.fbx", "a.csx.meta", "x.sbproj"] {
			assert!(!loose_file_allowed(path, false), "{path}");
			assert!(loose_file_allowed(path, true), "{path}");
		}
		for path in ["a.csx", "a.scss", "sounds/a.ogg", "objects/a.json"] {
			assert!(loose_file_allowed(path, false), "{path}");
		}
	}
}

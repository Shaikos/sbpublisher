use std::path::PathBuf;

use crate::{
	extract::{extract, ExtractDestination},
	game_addons::InstalledAddon,
};

lazy_static! {
	pub static ref CLI_MODE: bool = std::env::args_os().len() > 1;
}

pub(super) fn stdin() -> bool {
	use clap::{Arg, Command};

	if !*CLI_MODE {
		return false;
	}

	// Remove the logging::panic() hook
	let _ = std::panic::take_hook();

	let command = Command::new("sbpublisher");

	let matches = command
	.version(env!("CARGO_PKG_VERSION"))
	.author("William Venner <william@venner.io>")
	.about("Copies installed s&box addons")
	.args(&[
		Arg::new("extract")
		.short('e')
		.long("extract")
		.value_name("FOLDER")
		.help("Copies an installed item, from steamapps/workshop/content/590830"),

		Arg::new("out")
		.short('o')
		.long("out")
		.value_name("PATH")
		.help("The folder to copy the files to. Defaults to a new one in the temp directory, which is then opened.")
		.requires("extract")
	])
	.get_matches();

	if let Some(path) = matches.get_one::<String>("extract") {
		let addon = match InstalledAddon::open(path.as_ref()) {
			Ok(addon) if addon.is_known() => addon,
			_ => {
				std::eprintln!("This folder is not an installed s&box item.");
				std::process::exit(1);
			}
		};
		let out = matches.get_one::<String>("out");
		let destination = out.map_or(ExtractDestination::Temp, |out| ExtractDestination::Directory(PathBuf::from(out)));
		let Some(folder) = extract(&addon, &destination, &transaction!()) else { std::process::exit(1) };
		std::println!("{}", folder.display());
		if out.is_none() {
			crate::path::open(folder);
		}
	}

	true
}

# sbpublisher

A Workshop publisher for [s&box](https://sbox.game) addons, without opening the editor.

sbpublisher is based on [gmpublisher](https://github.com/WilliamVenner/gmpublisher) by William Venner,
which does the same for Garry's Mod.

## Download

Get `sbpublisher_x.y.z_x64-setup.exe` from the [latest release](https://github.com/Shaikos/sbpublisher/releases/latest), run it, and keep Steam
open while you use sbpublisher. It needs 64-bit Windows 10 or 11, and a Steam account that owns s&box.

The installer is not signed, so Windows may show a blue "Windows protected your PC" screen: choose *More info*, then
*Run anyway*.

## What it does

* Publishes and updates s&box addons on the Steam Workshop
* Picks the same files as the s&box editor, from the project's `.sbproj`
* Keeps the Workshop id in the `.sbproj`, so the editor and sbpublisher update the same item
* Lists the addons, maps and dupes installed on your computer, shows their files and extracts them
* Downloads addons and whole collections from pasted links
* Shows what takes space on your disk

Games, maps and clothing are not supported: publish them from the editor. Models, materials and scenes
must have been compiled by the editor first.

## Building

You need Node.js, Rust and, on Windows, the Visual Studio C++ Build Tools with a Windows SDK.

```
npm install
npm run tauri dev
npm run tauri build
```

Pushing a version tag, like `1.0.0`, builds the installer on GitHub and publishes it as a release. The version is in
`package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`.

## License

[GPL-3.0](LICENSE), like gmpublisher. Copyright 2021 William Venner, 2026 Shaike.

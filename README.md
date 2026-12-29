# sbpublisher

A Workshop publisher for [s&box](https://sbox.game) addons, without opening the editor.

sbpublisher is based on [gmpublisher](https://github.com/WilliamVenner/gmpublisher) by William Venner,
which does the same for Garry's Mod.

> Work in progress. Publishing is being ported first; the other tools still expect Garry's Mod addons.

## What it does

* Publishes and updates s&box addons on the Steam Workshop
* Picks the same files as the s&box editor, from the project's `.sbproj`
* Keeps the Workshop id in the `.sbproj`, so the editor and sbpublisher update the same item

Games, maps and clothing are not supported: publish them from the editor. Models, materials and scenes
must have been compiled by the editor first.

## Building

You need Node.js, Rust and, on Windows, the Visual Studio C++ Build Tools with a Windows SDK.

```
npm install
npm run tauri dev
npm run tauri build
```

## License

[GPL-3.0](LICENSE), like gmpublisher. Copyright 2021 William Venner, 2026 Shaike.

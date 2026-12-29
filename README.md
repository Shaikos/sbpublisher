<p align="center"><img src=".github/images/logo.png" width="128" alt=""/></p>

<h1 align="center">sbpublisher</h1>

<p align="center">Publish and manage your <a href="https://sbox.game">s&box</a> addons, without opening the editor.</p>

<h2 align="center"><a href="https://github.com/Shaikos/sbpublisher/releases/latest">Download</a></h2>

<p align="center"><img src=".github/images/my-workshop.png" alt="Your addons, with their subscribers and ratings"/></p>

## 📦 Installation

1. Download `sbpublisher_x.y.z_x64-setup.exe` from the [latest release](https://github.com/Shaikos/sbpublisher/releases/latest).
2. Run it. It doesn't need administrator rights.
3. Open Steam, then sbpublisher.

You need 64-bit Windows 10 or 11, and s&box in your Steam library.

> The installer is not signed, so Windows may show a blue "Windows protected your PC" screen. Choose *More info*, then
> *Run anyway*.

## ✨ Features

### Publish and update your addons

Pick your project's folder: sbpublisher reads its `.sbproj`, shows what will be uploaded, and warns you about missing or
outdated files. An update only changes what you edited. The Workshop id stays in the `.sbproj`, so you can go back and forth
between the s&box editor and sbpublisher.

![The publishing screen, with the files, the description and the changelog of an addon](.github/images/publish.png)

### Browse and extract what is installed

Look inside the addons, maps and dupes on your computer, and copy them wherever you want.

![The files of an installed addon](.github/images/installed-addons.png)

### Download in bulk

Paste links, ids or whole collections.

![The downloader, with four extracted addons](.github/images/downloader.png)

### See what takes space on your disk

![The size analyzer, where two maps take nearly all the space](.github/images/size-analyzer.png)

### And also

* Search through all your addons
* Animated GIFs as Workshop icons
* Command line: `sbpublisher --extract <folder> --out <folder>`

## 🌍 Languages

English and French are complete. German, Spanish, Korean, Dutch, Polish, Portuguese (Brazil), Russian, Turkish, Ukrainian and
Chinese come from gmpublisher, with some texts still in English.

## ❓ What it doesn't do

* Games, maps and clothing can't be published: use the s&box editor.
* Models, materials and scenes must have been compiled by the editor first.

## 🔧 Building

You need Node.js, Rust and, on Windows, the Visual Studio C++ Build Tools with a Windows SDK.

```
npm install
npm run tauri dev
npm run tauri build
```

Pushing a version tag, like `1.0.0`, builds the installer on GitHub and publishes it as a release. The version is in
`package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`.

## ❤️ Credits

sbpublisher is based on [gmpublisher](https://github.com/WilliamVenner/gmpublisher) by William Venner, which does the same for
Garry's Mod.

[GPL-3.0](LICENSE). Copyright 2021 William Venner, 2026 Shaike. Not affiliated with Facepunch or Valve.

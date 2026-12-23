<div align="center">

<img src="assets/banner.webp" alt="upscayl-tui: AI image upscaling, right in your terminal. A photo of Earth, 360x252 pixels on the left and upscaled to 1440x1008 on the right." width="100%">

<br><br>

[![CI](https://github.com/crynoq/upscayl-tui/actions/workflows/ci.yml/badge.svg)](https://github.com/crynoq/upscayl-tui/actions/workflows/ci.yml)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-8b7cf6)](LICENSE)
[![Made with Rust](https://img.shields.io/badge/made%20with-Rust-38bdf8?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Pull requests welcome](https://img.shields.io/badge/PRs-welcome-4ade80)](CONTRIBUTING.md)

**[Install](#install)** · **[Use](#use)** · **[Models](#models)** · **[Terminals](#terminal-support)** · **[Questions](#questions)**

</div>

Turn small, blurry images into large, sharp ones without leaving the terminal. **upscayl-tui** is a fast interface for [Upscayl](https://github.com/upscayl/upscayl), written in Rust. It shows real images, not just text, so you can compare before and after on the spot. Everything runs on your own GPU, and your images never leave your computer.

<div align="center">
<img src="assets/demo.gif" alt="Choosing an image, upscaling it, moving the comparison slider and zooming in" width="100%">
<sub>Pick, upscale, compare. Recorded in Konsole.</sub>
</div>

## Features

- 🔍 **Real before/after comparison.** Drag a slider or view side by side, then zoom and pan.
- 🖼️ **File browser with previews.** You can also drop a file on the terminal or paste an image with `Ctrl+V`.
- 📁 **Whole folders at once.** One bad image doesn't stop the batch.
- ✨ **Double Upscayl.** Run the model twice on an image for bigger enlargements.
- 🎛️ **Every output setting.** 1x to 16x or an exact width, PNG, JPG or WebP, compression, tile size, GPU, TTA and metadata.
- 🛟 **Safe to stop.** Results go to a temporary file first, so you never get half an image or lose an old one.
- 🖱️ **Keyboard and mouse.** With five themes and desktop notifications.

<table>
<tr>
<td width="50%"><img src="assets/browser.webp" alt="File browser with an image preview"><br><div align="center"><b>Browse with previews</b></div></td>
<td width="50%"><img src="assets/zoom.webp" alt="Zoomed in on the comparison slider"><br><div align="center"><b>Zoom in on the details</b></div></td>
</tr>
<tr>
<td><img src="assets/side-by-side.webp" alt="Original and upscaled image side by side"><br><div align="center"><b>Compare side by side</b></div></td>
<td><img src="assets/models.webp" alt="List of the seven models"><br><div align="center"><b>Choose a model</b></div></td>
</tr>
</table>

<details>
<summary><b>🎨 See the themes</b></summary>
<br>

| Light | Dracula | Nord |
| :---: | :---: | :---: |
| ![Light theme](assets/light.webp) | ![Dracula theme](assets/dracula.webp) | ![Nord theme](assets/nord.webp) |

The default theme is in the pictures above. The fifth, `terminal`, uses your terminal's own colours.

</details>

## Install

**1. Get what it needs**

- [Upscayl](https://upscayl.org), for its engine and models
- A GPU with Vulkan support
- A recent stable [Rust](https://rustup.rs) toolchain
- Optional: `exiftool`, to copy image metadata

**2. Build and install**

```bash
git clone https://github.com/crynoq/upscayl-tui
cd upscayl-tui
./install.sh
```

This installs to `/usr/local/bin` and asks for `sudo` only if needed.

<details>
<summary>Install without <code>sudo</code>, or uninstall</summary>
<br>

```bash
PREFIX=~/.local ./install.sh   # only for you
./install.sh --uninstall       # use the same PREFIX as before
```

</details>

## Use

```bash
upscayl-tui                 # start and pick an image
upscayl-tui photo.jpg       # open an image
upscayl-tui ~/Pictures/old  # open a folder as a batch
```

Then press <kbd>u</kbd>. That's it.

| Key | Action | | Key | Action |
| :---: | --- | --- | :---: | --- |
| <kbd>o</kbd> | Select an image or folder | | <kbd>[</kbd> <kbd>]</kbd> | Move the slider |
| <kbd>m</kbd> | Choose a model | | <kbd>+</kbd> <kbd>-</kbd> <kbd>0</kbd> | Zoom in, out, reset |
| <kbd>u</kbd> | Upscayl | | <kbd>Shift</kbd> + arrows | Pan |
| <kbd>s</kbd> | Stop | | <kbd>v</kbd> | Slider or side by side |
| <kbd>f</kbd> | Open the output folder | | <kbd>Tab</kbd> | Next tab |
| <kbd>?</kbd> | Show all keys | | <kbd>q</kbd> | Quit |

With the mouse, drag the slider and scroll to zoom.

## Models

| Model | Best for | Note |
| --- | --- | --- |
| **Upscayl Standard** | Most images. Start here. | |
| **Upscayl Lite** | Most images, when speed matters | |
| **High Fidelity** | Realistic detail and smooth textures | |
| **Digital Art** | Illustrations and digital art | |
| **Remacri** | Natural images, with extra sharpness and detail | Non-commercial use only |
| **Ultramix** | Natural images, balanced sharpness and detail | Non-commercial use only |
| **Ultrasharp** | Natural images, focused on sharpness | Non-commercial use only |

You can also add your own NCNN models: choose their folder under **Settings > Custom models**.

## Terminal support

The best image format is chosen for your terminal automatically.

| Format | Terminals |
| --- | --- |
| Kitty graphics | Konsole, Kitty, Ghostty |
| iTerm2 images | iTerm2, WezTerm, VS Code, Warp, Tabby, Hyper, mintty |
| Sixel | foot, Black Box, and others that report support |
| Coloured blocks | Everything else, at low resolution |

> [!NOTE]
> Only Konsole and coloured blocks have been tested so far. If a preview looks wrong, try `--graphics blocks` and please [tell us which terminal you use](https://github.com/crynoq/upscayl-tui/issues).

## Questions

<details>
<summary><b>It says the engine was not found</b></summary>
<br>

The usual install locations and your `PATH` are searched. If Upscayl is somewhere else, point to it:

```bash
upscayl-tui --engine /path/to/upscayl-bin --models /path/to/models
```

The variables `UPSCAYL_BIN` and `UPSCAYL_MODELS` do the same.

</details>

<details>
<summary><b>Does it work on macOS or Windows?</b></summary>
<br>

Perhaps. It looks for Upscayl there, but only Linux has been tested. Reports are very welcome.

</details>

<details>
<summary><b>Why is my phone photo sideways?</b></summary>
<br>

The engine ignores the rotation stored in the photo. Turn on **Copy image metadata** in the settings, which needs `exiftool`.

</details>

<details>
<summary><b>Why does a batch start the engine for every image?</b></summary>
<br>

In the engine's own folder mode, a GPU fault on one image can corrupt the ones after it. Separate runs prevent that, and add about a second per image.

</details>

<details>
<summary><b>Where are my settings?</b></summary>
<br>

On Linux, in `~/.config/upscayl-tui/settings.json`.

</details>

## Contributing

Bug reports, ideas and pull requests are welcome. Testing on another terminal, GPU or system helps most. [CONTRIBUTING.md](CONTRIBUTING.md) explains where things are and how to run the checks.

## Credits

- [Upscayl](https://github.com/upscayl/upscayl) by Nayam Amarshe and TGS963: the engine, the models and the original app. This is an independent project, not affiliated with them.
- [Yazi](https://github.com/sxyazi/yazi) by sxyazi: the approach to image previews ([licence](LICENSE-YAZI)).
- [Ratatui](https://ratatui.rs) and [ratatui-image](https://github.com/ratatui/ratatui-image): the interface.
- Demo photo: Earth from Apollo 17, NASA, public domain.

Licensed under [AGPL-3.0](LICENSE), like Upscayl.

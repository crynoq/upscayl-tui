<div align="center">

# ▲ upscayl-tui

**AI image upscaling in your terminal, with a real before/after preview.**

A Rust terminal interface for [Upscayl](https://github.com/upscayl/upscayl).

[![CI](https://github.com/crynoq/upscayl-tui/actions/workflows/ci.yml/badge.svg)](https://github.com/crynoq/upscayl-tui/actions/workflows/ci.yml)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-8b7cf6)](LICENSE)
[![Rust](https://img.shields.io/badge/made%20with-Rust-38bdf8)](https://www.rust-lang.org)

![Moving the slider between the original and the upscaled image](assets/demo.gif)

</div>

## Features

- **Single images, whole folders, and Double Upscayl**, with live progress and a stop key
- **Before/after comparison:** slider or side by side, with zoom and pan
- **File browser with image previews**, or drop a file on the terminal, or paste an image with `Ctrl+V`
- **All seven Upscayl models**, plus your own NCNN models
- **All the output settings:** 1x to 16x or a custom width, PNG/JPG/WebP, compression, tile size, GPU choice, TTA, metadata copying
- **Keyboard and mouse**, five themes, desktop notifications, a log you can copy
- **Safe by design:** results are written to a temporary file first, so stopping or failing never leaves a broken image or damages an old one

| Zoomed comparison | File browser |
| --- | --- |
| ![Zoomed in on the comparison](assets/zoom.webp) | ![File browser with an image preview](assets/browser.webp) |

## Install

You need:

- [Upscayl](https://upscayl.org) itself. This project uses its engine and models.
- A GPU with Vulkan support.
- A recent stable [Rust](https://rustup.rs) toolchain, to build it.
- Optional: `exiftool`, to copy image metadata.

```bash
git clone https://github.com/crynoq/upscayl-tui
cd upscayl-tui
./install.sh
```

This installs to `/usr/local/bin` and asks for `sudo` when it is needed. To install only for yourself, use `PREFIX=~/.local ./install.sh`. To remove it, run `./install.sh --uninstall` with the same `PREFIX`.

## Use

```bash
upscayl-tui                 # start and pick an image
upscayl-tui photo.jpg       # open an image
upscayl-tui ~/Pictures/old  # open a folder as a batch
```

| Key | Action |
| --- | --- |
| `o` | Select an image or folder |
| `m` | Choose a model |
| `u` | Upscayl |
| `s` | Stop |
| `[` `]` or drag | Move the slider |
| `+` `-` `0` or wheel | Zoom, reset |
| `Shift` + arrows | Pan |
| `v` | Slider or side by side |
| `f` | Open the output folder |
| `Tab` | Next tab |
| `?` | All keys |

Settings are kept in `~/.config/upscayl-tui/settings.json` on Linux.

### If the engine is not found

The usual install locations and `PATH` are searched. Otherwise, point to the files:

```bash
upscayl-tui --engine /path/to/upscayl-bin --models /path/to/models
```

`UPSCAYL_BIN` and `UPSCAYL_MODELS` do the same.

## Terminal support

The best image protocol is chosen for your terminal. Others fall back to coloured text blocks, which work everywhere but are coarse.

| Protocol | Terminals |
| --- | --- |
| Kitty | Kitty, Ghostty |
| Kitty, direct placement | Konsole |
| iTerm2 | iTerm2, WezTerm, VS Code, Warp, Tabby, Hyper, mintty |
| Sixel | foot, Black Box, others that report support |

Only Konsole has been tested so far. If the preview looks wrong, try another protocol, such as `--graphics blocks`, and please [open an issue](https://github.com/crynoq/upscayl-tui/issues).

## Good to know

- Developed and tested on Linux. macOS and Windows are untested.
- Batches run one engine process per image. A GPU fault on one image then cannot corrupt the others, which can happen in the engine's own folder mode. It adds about a second per image.
- The engine ignores EXIF rotation. Turn on **Copy image metadata** to keep phone photos upright.
- The Remacri, Ultramix and Ultrasharp models are for non-commercial use only.

## Contributing

Bug reports and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Credits

- [Upscayl](https://github.com/upscayl/upscayl) by Nayam Amarshe and TGS963: the engine, the models and the original app. This is an independent project, not affiliated with them.
- [Yazi](https://github.com/sxyazi/yazi) by sxyazi: the approach to image previews ([licence](LICENSE-YAZI)).
- [Ratatui](https://ratatui.rs) and [ratatui-image](https://github.com/ratatui/ratatui-image).
- Demo photo: Apollo 17, NASA, public domain.

## License

[AGPL-3.0](LICENSE), like Upscayl.

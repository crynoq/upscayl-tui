# Contributing

Thanks for helping. For anything large, please open an issue first.

## Before a pull request

```bash
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
```

The tests use a stand-in for the engine, so they need neither Upscayl nor a GPU. For changes to the preview, say which terminal you tested.

## Where things are

| File | Purpose |
| --- | --- |
| `src/main.rs` | Arguments and the event loop |
| `src/app.rs` | State and input handling |
| `src/ui.rs` | Drawing and themes |
| `src/engine.rs` | Finding and running `upscayl-bin` |
| `src/preview.rs` | Decoding and composing the comparison |
| `src/graphics.rs` | Terminal image protocols |
| `src/browser.rs` | File browser |
| `src/settings.rs` | Saved settings and statistics |

The engine exits with status 0 even when it fails. Judge success by its output and the resulting file, as `engine.rs` does.

## Especially useful

- Reports on terminals other than Konsole
- Testing on macOS, Windows, and AMD or Intel GPUs
- Packages for Linux distributions

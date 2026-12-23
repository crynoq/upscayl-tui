mod app;
mod browser;
mod engine;
mod preview;
mod settings;
mod ui;

use std::{io::stdout, path::PathBuf, sync::mpsc::channel, time::Duration};

use anyhow::{Result, bail};
use ratatui::crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event,
    },
    execute,
};
use ratatui_image::picker::{Picker, ProtocolType};

const HELP: &str = "\
Terminal UI for Upscayl, the AI image upscaler

Usage: upscayl-tui [OPTIONS] [IMAGE|FOLDER]

Options:
      --engine <FILE>    Path to upscayl-bin       [env: UPSCAYL_BIN]
      --models <FOLDER>  Path to the models folder [env: UPSCAYL_MODELS]
      --graphics <KIND>  How to draw previews: kitty, sixel, iterm2 or blocks
                         (default: detected from the terminal)
  -h, --help             Show this help
  -V, --version          Show the version";

#[derive(Default)]
struct Args {
    engine: Option<PathBuf>,
    models: Option<PathBuf>,
    graphics: Option<ProtocolType>,
    input: Option<PathBuf>,
}

fn parse_args() -> Result<Option<Args>> {
    let mut args = Args::default();
    let mut it = std::env::args_os().skip(1);
    let mut only_paths = false;
    while let Some(a) = it.next() {
        let flag = if only_paths { None } else { a.to_str() };
        match flag {
            Some("-h" | "--help") => {
                println!("{HELP}");
                return Ok(None);
            }
            Some("-V" | "--version") => {
                println!("upscayl-tui {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            Some("--graphics") => {
                args.graphics = Some(match it.next().as_deref().and_then(|v| v.to_str()) {
                    Some("kitty") => ProtocolType::Kitty,
                    Some("sixel") => ProtocolType::Sixel,
                    Some("iterm2") => ProtocolType::Iterm2,
                    Some("blocks") => ProtocolType::Halfblocks,
                    _ => bail!("--graphics needs one of: kitty, sixel, iterm2, blocks"),
                });
            }
            Some("--") => only_paths = true,
            Some(f @ ("--engine" | "--models")) => {
                let Some(v) = it.next() else {
                    bail!("{f} needs a path");
                };
                if f == "--engine" {
                    args.engine = Some(v.into());
                } else {
                    args.models = Some(v.into());
                }
            }
            Some(f) if f.starts_with('-') => bail!("unknown option {f} (see --help)"),
            _ if args.input.is_some() => {
                bail!("only one image or folder can be opened; use a folder for batches")
            }
            _ => args.input = Some(a.into()),
        }
    }
    Ok(Some(args))
}

fn main() -> Result<()> {
    let Some(args) = parse_args()? else {
        return Ok(());
    };
    let (settings, settings_error) = match settings::Settings::load() {
        Ok(s) => (s, None),
        Err(e) => {
            // Keep the unreadable file: saving would otherwise overwrite it.
            if let Some(p) = settings::path() {
                let _ = std::fs::rename(&p, p.with_extension("json.bak"));
            }
            (Default::default(), Some(e))
        }
    };
    let engine = engine::Engine::find(args.engine, args.models);

    let mut terminal = ratatui::init();
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(stdout(), DisableMouseCapture, DisableBracketedPaste);
        hook(info);
    }));
    execute!(stdout(), EnableMouseCapture, EnableBracketedPaste)?;
    // The query must run in raw mode and before anything else reads stdin.
    let mut picker = Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks());
    // Konsole reports Sixel support, but its iTerm2 image support works better.
    let konsole = std::env::var_os("KONSOLE_VERSION").is_some()
        && picker.protocol_type() == ProtocolType::Sixel;
    if let Some(p) = args.graphics.or(konsole.then_some(ProtocolType::Iterm2)) {
        picker.set_protocol_type(p);
    }
    let graphics = format!("{:?}", picker.protocol_type());

    let (tx, rx) = channel();
    let preview = app::spawn_preview(picker, tx.clone());
    let mut app = app::App::new(settings, engine, graphics, tx, preview);
    if let Some(e) = settings_error {
        app.toast(
            app::Level::Error,
            format!("Settings could not be read, using defaults: {e:#}"),
        );
    }
    if let Some(p) = args.input {
        app.open(&p);
    }

    let result = (|| -> Result<()> {
        let mut dirty = true;
        while !app.quit {
            while let Ok(m) = rx.try_recv() {
                app.on_msg(m);
                dirty = true;
            }
            dirty |= app.tick();
            if dirty {
                terminal.draw(|f| ui::draw(f, &mut app))?;
                app.sync_view();
                dirty = false;
            }
            if event::poll(Duration::from_millis(40))? {
                // Take everything queued, so fast mouse drags do not lag behind.
                loop {
                    match event::read()? {
                        Event::Key(k) => app.on_key(k),
                        Event::Mouse(m) => app.on_mouse(m),
                        Event::Paste(t) => app.on_paste(&t),
                        _ => {}
                    }
                    if !event::poll(Duration::ZERO)? {
                        break;
                    }
                }
                dirty = true;
                app.save_settings();
            }
        }
        Ok(())
    })();

    app.shutdown();
    let _ = execute!(stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::restore();
    result
}

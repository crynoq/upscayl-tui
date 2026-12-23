//! Application state and input handling. Drawing lives in `ui`.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, mpsc::Sender},
    time::{Duration, Instant},
};

use ratatui::{
    crossterm::event::{
        KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    },
    layout::{Position, Rect, Size},
};

use crate::{
    browser::{Browser, Purpose, parse_dropped},
    engine::{self, Control, Engine, Event, Job, MODELS, Outcome, Params},
    graphics::{Direct, Driver, Picture},
    preview::{self, MAX_ZOOM, Reply, Request, View},
    settings::{Format, Settings},
    ui::THEMES,
};

pub enum Msg {
    Engine(Event),
    Preview(Reply),
    Thumb(Reply),
    Gpus(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Upscayl,
    Settings,
    Log,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Upscayl, Tab::Settings, Tab::Log];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Batch,
    Input,
    Model,
    Double,
    Scale,
    Output,
    Start,
    Format,
    Compression,
    CustomWidth,
    TileSize,
    GpuId,
    Tta,
    CopyMetadata,
    Overwrite,
    RememberOutput,
    Notifications,
    CustomModels,
    Theme,
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(Tab),
    Row(Row),
    /// Clickable track of a slider row.
    Track(Row),
    Item(usize),
    Image,
    Stop,
    OpenFolder,
}

pub enum Popup {
    Browser(Browser),
    Models(usize),
    Input { row: Row, text: String },
    ConfirmReset,
    Help,
}

pub struct Running {
    pub ctl: Arc<Control>,
    pub handle: Option<std::thread::JoinHandle<()>>,
    pub started: Instant,
    pub total: usize,
    pub passes: usize,
    pub item: usize,
    pub pass: usize,
    pub fraction: f64,
    pub converting: bool,
    pub stopping: bool,
}

impl Running {
    pub fn overall(&self) -> f64 {
        let item = (self.pass as f64 + self.fraction) / self.passes as f64;
        ((self.item as f64 + item) / self.total.max(1) as f64).clamp(0.0, 1.0)
    }
}

/// Preview of the image selected in the file browser.
#[derive(Default)]
pub struct Thumb {
    pub path: Option<PathBuf>,
    /// Dimensions and file size.
    pub info: String,
    /// `None` while loading.
    pub frame: Option<Result<(Picture, Size), String>>,
    pub area: Size,
    sent_area: Size,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Level {
    Info,
    Error,
}

pub struct Toast {
    pub level: Level,
    pub text: String,
    pub until: Instant,
}

pub struct App {
    pub settings: Settings,
    saved: Settings,
    pub engine: Result<Engine, String>,
    pub gpus: Vec<String>,
    pub graphics: String,
    pub tab: Tab,
    pub focus: [Row; 2],
    pub batch: bool,
    pub input: Option<PathBuf>,
    pub dims: Option<(u32, u32)>,
    pub batch_count: usize,
    pub output_dir: Option<PathBuf>,
    pub running: Option<Running>,
    /// Result of the last run, shown until the input changes.
    pub outcome: Option<Outcome>,
    pub upscaled: Option<PathBuf>,
    pub popup: Option<Popup>,
    pub toast: Option<Toast>,
    pub logs: VecDeque<String>,
    pub log_scroll: usize,
    pub hits: Vec<(Rect, Hit)>,
    pub view: View,
    sent_view: Option<View>,
    pub frame: Option<(Picture, Size)>,
    pub preview_error: Option<String>,
    pub thumb: Thumb,
    /// Image to place over the text once it is drawn.
    pub overlay: Option<(Arc<Direct>, Rect)>,
    pub quit: bool,
    drag: Option<Hit>,
    clipboard: Option<arboard::Clipboard>,
    tx: Sender<Msg>,
    preview: Sender<Request>,
    thumbs: Sender<Request>,
}

impl App {
    pub fn new(
        settings: Settings,
        engine: Result<Engine, String>,
        graphics: String,
        tx: Sender<Msg>,
        preview: Sender<Request>,
        thumbs: Sender<Request>,
    ) -> Self {
        let output_dir = settings
            .output_dir
            .clone()
            .filter(|_| settings.remember_output);
        let mut app = Self {
            saved: settings.clone(),
            view: View {
                side_by_side: settings.side_by_side,
                ..View::default()
            },
            settings,
            engine,
            gpus: vec![],
            graphics,
            tab: Tab::Upscayl,
            focus: [Row::Input, Row::Format],
            batch: false,
            input: None,
            dims: None,
            batch_count: 0,
            output_dir,
            running: None,
            outcome: None,
            upscaled: None,
            popup: None,
            toast: None,
            logs: VecDeque::new(),
            log_scroll: 0,
            hits: vec![],
            sent_view: None,
            frame: None,
            preview_error: None,
            thumb: Thumb::default(),
            overlay: None,
            quit: false,
            drag: None,
            clipboard: None,
            tx,
            preview,
            thumbs,
        };
        match &app.engine {
            Ok(e) => {
                let e = e.clone();
                app.log(format!("Engine: {}", e.bin.display()));
                app.log(format!("Models: {}", e.models.display()));
                let tx = app.tx.clone();
                std::thread::spawn(move || tx.send(Msg::Gpus(e.gpus())));
            }
            Err(e) => {
                let e = e.clone();
                app.log(e);
            }
        }
        if !app.models().contains(&app.settings.model) && app.engine.is_ok() {
            app.log(format!("Model {} is not available", app.settings.model));
            app.settings.model = app.models().first().cloned().unwrap_or_default();
        }
        app
    }

    // ---- queries ----

    pub fn rows(&self) -> Vec<Row> {
        match self.tab {
            Tab::Upscayl => [
                Row::Batch,
                Row::Input,
                Row::Model,
                Row::Double,
                Row::Scale,
                Row::Output,
                Row::Start,
            ]
            .into_iter()
            .filter(|r| !(self.batch && *r == Row::Double))
            .collect(),
            Tab::Settings => vec![
                Row::Format,
                Row::Compression,
                Row::CustomWidth,
                Row::TileSize,
                Row::GpuId,
                Row::Tta,
                Row::CopyMetadata,
                Row::Overwrite,
                Row::RememberOutput,
                Row::Notifications,
                Row::CustomModels,
                Row::Theme,
                Row::Reset,
            ],
            Tab::Log => vec![],
        }
    }

    pub fn focused(&self) -> Option<Row> {
        match self.tab {
            Tab::Upscayl => Some(self.focus[0]),
            Tab::Settings => Some(self.focus[1]),
            Tab::Log => None,
        }
    }

    fn set_focus(&mut self, row: Row) {
        match self.tab {
            Tab::Upscayl => self.focus[0] = row,
            Tab::Settings => self.focus[1] = row,
            Tab::Log => {}
        }
    }

    /// Bundled models in Upscayl's order, then custom ones.
    pub fn models(&self) -> Vec<String> {
        let Ok(e) = &self.engine else { return vec![] };
        let present = engine::list_models(&e.models);
        let mut v: Vec<String> = MODELS
            .iter()
            .map(|m| m.id.to_string())
            .filter(|m| present.contains(m))
            .collect();
        for m in present.into_iter().chain(self.custom_models()) {
            if !v.contains(&m) {
                v.push(m);
            }
        }
        v
    }

    fn custom_models(&self) -> Vec<String> {
        self.settings
            .custom_models
            .as_deref()
            .map(engine::list_models)
            .unwrap_or_default()
    }

    fn params(&self) -> Option<Params> {
        let e = self.engine.as_ref().ok()?;
        let bundled = engine::list_models(&e.models).contains(&self.settings.model);
        let dir = match &self.settings.custom_models {
            Some(d) if !bundled => std::path::absolute(d).unwrap_or(d.clone()),
            _ => e.models.clone(),
        };
        Some(Params::new(&self.settings, dir, self.batch))
    }

    pub fn output_size(&self) -> Option<(u64, u64)> {
        Some(self.params()?.output_size(self.dims?))
    }

    // ---- small helpers ----

    pub fn log(&mut self, line: impl Into<String>) {
        self.logs.push_back(line.into());
        if self.logs.len() > 5000 {
            self.logs.pop_front();
        }
        if self.log_scroll > 0 {
            self.log_scroll += 1; // Keep the visible lines in place while scrolled up.
        }
    }

    pub fn toast(&mut self, level: Level, text: impl Into<String>) {
        let text = text.into();
        self.log(text.clone());
        let secs = if level == Level::Error { 10 } else { 4 };
        self.toast = Some(Toast {
            level,
            text,
            until: Instant::now() + Duration::from_secs(secs),
        });
    }

    pub fn save_settings(&mut self) {
        self.settings.side_by_side = self.view.side_by_side;
        self.settings.output_dir = self.output_dir.clone();
        if self.settings != self.saved {
            self.saved = self.settings.clone();
            if let Err(e) = self.settings.save() {
                self.toast(Level::Error, format!("Couldn't save settings: {e:#}"));
            }
        }
    }

    /// Time-based updates. Returns true if a redraw is needed.
    pub fn tick(&mut self) -> bool {
        if self
            .toast
            .as_ref()
            .is_some_and(|t| t.until < Instant::now())
        {
            self.toast = None;
            return true;
        }
        self.running.is_some()
    }

    /// Asks the worker for a new frame if the view changed since the last request.
    pub fn sync_view(&mut self) {
        if self.sent_view.as_ref() != Some(&self.view) && self.view.area != Size::default() {
            self.sent_view = Some(self.view.clone());
            let _ = self.preview.send(Request::View(self.view.clone()));
        }
        let area = self.thumb.area;
        if self.thumb.sent_area != area && area != Size::default() {
            self.thumb.sent_area = area;
            let _ = self.thumbs.send(Request::View(View {
                area,
                ..View::default()
            }));
        }
    }

    /// Loads the preview for the file browser's selection. Call before drawing.
    pub fn sync_thumb(&mut self) {
        let path = match &self.popup {
            Some(Popup::Browser(b)) => b.selected_image(),
            _ => None,
        };
        if path == self.thumb.path {
            return;
        }
        self.thumb.frame = None;
        self.thumb.info.clear();
        self.thumb.path = path.clone();
        let _ = self.thumbs.send(match path {
            Some(original) => {
                if let Ok((w, h)) = engine::dimensions(&original) {
                    self.thumb.info = format!("{w}x{h}");
                }
                if let Ok(m) = original.metadata() {
                    self.thumb.info += &format!("  {}", file_size(m.len()));
                }
                Request::Show {
                    original,
                    upscaled: None,
                }
            }
            None => Request::Clear,
        });
    }

    // ---- actions ----

    fn clear_input(&mut self) {
        self.input = None;
        self.dims = None;
        self.batch_count = 0;
        self.clear_result();
        self.frame = None;
        self.preview_error = None;
        let _ = self.preview.send(Request::Clear);
        if !self.settings.remember_output {
            self.output_dir = None;
        }
    }

    fn clear_result(&mut self) {
        self.outcome = None;
        self.upscaled = None;
        self.view.zoom = 1.0;
        self.view.center = (0.5, 0.5);
        self.view.split = 0.5;
    }

    fn busy(&mut self) -> bool {
        if self.running.is_some() {
            self.toast(Level::Info, "Upscayl is running. Press s to stop it first.");
            return true;
        }
        false
    }

    /// Selects an image, or a folder (which turns batch mode on).
    pub fn open(&mut self, path: &Path) {
        if self.busy() {
            return;
        }
        let path = match path.canonicalize() {
            Ok(p) => p,
            Err(e) => {
                return self.toast(Level::Error, format!("{}: {e}", path.display()));
            }
        };
        let is_dir = path.is_dir();
        if is_dir {
            let count = match engine::images_in(&path) {
                Ok(v) => v.len(),
                Err(e) => {
                    return self.toast(Level::Error, format!("{}: {e}", path.display()));
                }
            };
            self.clear_input();
            self.batch_count = count;
            if count == 0 {
                self.toast(
                    Level::Error,
                    "No PNG, JPG, JPEG, JFIF or WEBP images in that folder.",
                );
            }
        } else {
            let dims = match engine::dimensions(&path) {
                Ok(d) if engine::is_image(&path) => d,
                _ => {
                    return self.toast(
                        Level::Error,
                        "Invalid image. Select a PNG, JPG, JPEG, JFIF or WEBP file.",
                    );
                }
            };
            self.clear_input();
            self.dims = Some(dims);
            let _ = self.preview.send(Request::Show {
                original: path.clone(),
                upscaled: None,
            });
        }
        self.batch = is_dir;
        let dir = if is_dir {
            path.clone()
        } else {
            path.parent().unwrap_or(Path::new("/")).to_path_buf()
        };
        if self.output_dir.is_none() {
            self.output_dir = Some(dir.clone());
        }
        self.settings.last_dir = Some(dir);
        self.input = Some(path);
        self.tab = Tab::Upscayl;
        self.focus[0] = Row::Start;
    }

    fn browse(&mut self, purpose: Purpose) {
        if purpose != Purpose::OutputFolder && self.busy() {
            return;
        }
        let start = match purpose {
            Purpose::OutputFolder => self.output_dir.clone(),
            Purpose::ModelsFolder => self.settings.custom_models.clone(),
            _ => None,
        }
        .or_else(|| self.settings.last_dir.clone())
        .or_else(|| std::env::current_dir().ok())
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| "/".into());
        self.popup = Some(Popup::Browser(Browser::new(purpose, &start)));
    }

    fn browse_input(&mut self) {
        self.browse(if self.batch {
            Purpose::InputFolder
        } else {
            Purpose::InputImage
        });
    }

    fn picked(&mut self, purpose: Purpose, path: PathBuf) {
        match purpose {
            Purpose::InputImage | Purpose::InputFolder => self.open(&path),
            Purpose::OutputFolder => self.output_dir = Some(path),
            Purpose::ModelsFolder => {
                let n = engine::list_models(&path).len();
                self.settings.custom_models = Some(path);
                self.toast(Level::Info, format!("{n} custom models added."));
            }
        }
    }

    pub fn start(&mut self) {
        if self.busy() {
            return;
        }
        let engine = match &self.engine {
            Ok(e) => e.clone(),
            Err(e) => {
                let e = e.clone();
                return self.toast(Level::Error, e);
            }
        };
        let Some(input) = self.input.clone() else {
            return self.toast(
                Level::Error,
                if self.batch {
                    "Please select a folder to upscale."
                } else {
                    "Please select an image to upscale."
                },
            );
        };
        let Some(out) = self.output_dir.clone() else {
            return self.toast(Level::Error, "Please select an output folder first.");
        };
        let params = self.params().expect("engine is present");
        let target = if self.batch {
            params.batch_dir(&out)
        } else {
            out
        };
        let items = if self.batch {
            match engine::images_in(&input) {
                Ok(v) if v.is_empty() => {
                    return self.toast(Level::Error, "No images in that folder.");
                }
                Ok(v) => params.batch_items(&v, &target),
                Err(e) => return self.toast(Level::Error, e.to_string()),
            }
        } else {
            vec![(input.clone(), params.single_output(&input, &target))]
        };
        if let Err(e) = std::fs::create_dir_all(&target) {
            return self.toast(Level::Error, format!("{}: {e}", target.display()));
        }

        self.clear_result();
        let _ = self.preview.send(Request::Show {
            original: input,
            upscaled: None,
        });
        let (total, passes) = (items.len(), if params.double { 2 } else { 1 });
        let job = Job {
            engine,
            params,
            items,
        };
        let (ctl, handle) = engine::spawn(job, self.tx.clone(), Msg::Engine);
        self.running = Some(Running {
            ctl,
            handle: Some(handle),
            started: Instant::now(),
            total,
            passes,
            item: 0,
            pass: 0,
            fraction: 0.0,
            converting: false,
            stopping: false,
        });
        self.toast = None;
    }

    pub fn stop(&mut self) {
        if let Some(r) = &mut self.running {
            r.stopping = true;
            r.ctl.stop();
        }
    }

    /// Stops a running job and waits until its temporary files are gone.
    pub fn shutdown(&mut self) {
        self.stop();
        if let Some(h) = self.running.as_mut().and_then(|r| r.handle.take()) {
            let _ = h.join();
        }
        self.save_settings();
    }

    pub fn result_dir(&self) -> Option<PathBuf> {
        let o = self.outcome.as_ref()?;
        let first = o.done.first().or(o.skipped.first())?;
        first.parent().map(Into::into)
    }

    fn open_output(&mut self) {
        let Some(dir) = self.result_dir().or_else(|| self.output_dir.clone()) else {
            return self.toast(Level::Info, "No output folder selected yet.");
        };
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(windows) {
            "explorer"
        } else {
            "xdg-open"
        };
        if let Err(e) = spawn_quiet(Command::new(opener).arg(&dir)) {
            self.toast(Level::Error, format!("Couldn't run {opener}: {e}"));
        }
    }

    fn notify(&mut self, text: &str) {
        if !self.settings.notifications {
            return;
        }
        let result = if cfg!(target_os = "macos") {
            let script = format!("display notification \"{text}\" with title \"Upscayl\"");
            spawn_quiet(Command::new("osascript").args(["-e", &script]))
        } else if cfg!(windows) {
            return;
        } else {
            spawn_quiet(Command::new("notify-send").args(["-a", "Upscayl", "Upscayl", text]))
        };
        if let Err(e) = result {
            self.log(format!("Couldn't send a notification: {e}"));
        }
    }

    fn clipboard(&mut self) -> Result<&mut arboard::Clipboard, arboard::Error> {
        if self.clipboard.is_none() {
            self.clipboard = Some(arboard::Clipboard::new()?);
        }
        Ok(self.clipboard.as_mut().unwrap())
    }

    fn paste_clipboard(&mut self) {
        if self.busy() {
            return;
        }
        let img = match self.clipboard().and_then(|c| c.get_image()) {
            Ok(i) => i,
            Err(_) => {
                let text = self.clipboard().and_then(|c| c.get_text());
                return match text.ok().as_deref().and_then(parse_dropped) {
                    Some(p) => self.open(&p),
                    None => self.toast(Level::Error, "No image found in the clipboard."),
                };
            }
        };
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let dir = dirs::cache_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("upscayl-tui");
        let path = dir.join(format!("pasted-{secs}.png"));
        let saved = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| {
                image::save_buffer(
                    &path,
                    &img.bytes,
                    img.width as u32,
                    img.height as u32,
                    image::ColorType::Rgba8,
                )
                .map_err(|e| e.to_string())
            });
        if let Err(e) = saved {
            return self.toast(Level::Error, format!("Couldn't save the pasted image: {e}"));
        }
        // Results must not land in the cache folder, so default to Pictures.
        let last = self.settings.last_dir.clone();
        let keep = self
            .output_dir
            .clone()
            .filter(|_| self.settings.remember_output);
        self.open(&path);
        self.settings.last_dir = last;
        self.output_dir = keep.or_else(dirs::picture_dir).or_else(dirs::home_dir);
    }

    fn copy_logs(&mut self) {
        let text = Vec::from_iter(self.logs.iter().cloned()).join("\n");
        match self.clipboard().and_then(|c| c.set_text(text)) {
            Ok(()) => self.toast(Level::Info, "Logs copied."),
            Err(e) => self.toast(Level::Error, format!("Couldn't copy: {e}")),
        }
    }

    // ---- messages from worker threads ----

    pub fn on_msg(&mut self, msg: Msg) {
        match msg {
            Msg::Gpus(g) => {
                for gpu in &g {
                    self.log(format!("GPU: {gpu}"));
                }
                self.gpus = g;
            }
            Msg::Preview(r) => {
                if self.input.as_ref() != Some(&r.path) {
                    return;
                }
                match r.result {
                    Ok(frame) => {
                        self.preview_error = None;
                        self.frame = Some(frame);
                    }
                    Err(e) => {
                        self.log(e.clone());
                        self.frame = None;
                        self.preview_error = Some(e);
                    }
                }
            }
            Msg::Thumb(r) => {
                if self.thumb.path.as_ref() == Some(&r.path) {
                    self.thumb.frame = Some(r.result);
                }
            }
            Msg::Engine(Event::Log(l)) => self.log(l),
            Msg::Engine(Event::Progress {
                item,
                pass,
                fraction,
            }) => {
                if let Some(r) = &mut self.running {
                    (r.item, r.pass, r.fraction, r.converting) = (item, pass, fraction, false);
                }
            }
            Msg::Engine(Event::Converting) => {
                if let Some(r) = &mut self.running {
                    r.converting = true;
                }
            }
            Msg::Engine(Event::Finished(o)) => self.finished(o),
        }
    }

    fn finished(&mut self, o: Outcome) {
        let double = self.running.take().is_some_and(|r| r.passes == 2);
        if !o.done.is_empty() && !o.stopped {
            self.settings
                .stats
                .record(o.elapsed.as_secs_f64(), self.batch, double);
        }
        if o.stopped {
            self.toast(Level::Info, "Stopped.");
        } else if let (false, Some((_, e))) = (self.batch, o.failed.first()) {
            let hint = if e.contains("Invalid GPU") {
                " Check the GPU ID in Settings."
            } else if e.contains("tile size") {
                " Change the tile size in Settings, or set it to 0."
            } else {
                ""
            };
            self.toast(
                Level::Error,
                format!("{}.{hint}", e.trim_end_matches(['.', '!'])),
            );
            self.notify("Failed to upscale image!");
        } else if !o.failed.is_empty() {
            self.toast(
                Level::Error,
                format!(
                    "{} of the images failed. See the list or the log.",
                    o.failed.len()
                ),
            );
            self.notify("Images were upscayled but encountered some errors!");
        } else if let Some(e) = o.metadata_errors.first() {
            self.toast(
                Level::Error,
                format!("Saved, but couldn't copy metadata: {e}"),
            );
        } else if o.done.is_empty() && !o.skipped.is_empty() {
            self.toast(
                Level::Info,
                "Already upscayled: showing the existing result. Turn on Overwrite to redo it.",
            );
        } else {
            self.notify(if self.batch {
                "Images upscayled successfully!"
            } else {
                "Image upscayled successfully!"
            });
        }
        if !self.batch
            && let Some(p) = o.done.first().or(o.skipped.first())
        {
            self.upscaled = Some(p.clone());
            let _ = self.preview.send(Request::Show {
                original: self.input.clone().unwrap_or_default(),
                upscaled: Some(p.clone()),
            });
        }
        if !(o.done.is_empty() && o.skipped.is_empty() && o.failed.is_empty()) {
            self.outcome = Some(o);
        }
    }

    // ---- input ----

    pub fn on_paste(&mut self, text: &str) {
        match &mut self.popup {
            Some(Popup::Browser(b)) => {
                let path = parse_dropped(text).filter(|p| p.exists());
                b.query.clear();
                b.push(&path.map_or(text.trim().into(), |p| p.display().to_string()));
            }
            Some(Popup::Input { row, text: t }) => {
                let row = *row;
                t.extend(text.chars().filter(|c| accepts(row, *c)));
            }
            Some(_) => {}
            None => match parse_dropped(text) {
                Some(p) => self.open(&p),
                None => self.toast(Level::Error, "That is not a path to an image or folder."),
            },
        }
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        if self.popup.is_some() {
            return self.popup_key(key, ctrl);
        }
        if ctrl {
            if key.code == KeyCode::Char('v') {
                self.paste_clipboard();
            }
            return;
        }
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Char('q') => {
                if self.running.is_some() {
                    self.toast(
                        Level::Info,
                        "Still running. Press s to stop, or Ctrl+C to stop and quit.",
                    );
                } else {
                    self.quit = true;
                }
            }
            KeyCode::Char('?') | KeyCode::F(1) => self.popup = Some(Popup::Help),
            KeyCode::Tab => self.cycle_tab(1),
            KeyCode::BackTab => self.cycle_tab(2),
            KeyCode::Char(c @ '1'..='3') => self.tab = Tab::ALL[c as usize - '1' as usize],
            KeyCode::Char('u') => self.start(),
            KeyCode::Char('s') | KeyCode::Esc => self.stop(),
            KeyCode::Char('o') => self.browse_input(),
            KeyCode::Char('f') => self.open_output(),
            KeyCode::Char('m') => self.open_models(),
            KeyCode::Char('r') => {
                if !self.busy() {
                    self.clear_input();
                }
            }
            KeyCode::Char('c') if self.tab == Tab::Log => self.copy_logs(),
            KeyCode::Char('v') => self.view.side_by_side = !self.view.side_by_side,
            KeyCode::Char('+' | '=') => self.zoom(1.25, None),
            KeyCode::Char('-') => self.zoom(0.8, None),
            KeyCode::Char('0') => {
                self.view.zoom = 1.0;
                self.view.center = (0.5, 0.5);
            }
            KeyCode::Char('[') => self.view.split = (self.view.split - 0.05).max(0.0),
            KeyCode::Char(']') => self.view.split = (self.view.split + 0.05).min(1.0),
            KeyCode::Char('H') => self.pan(-0.2, 0.0),
            KeyCode::Char('L') => self.pan(0.2, 0.0),
            KeyCode::Char('K') => self.pan(0.0, -0.2),
            KeyCode::Char('J') => self.pan(0.0, 0.2),
            KeyCode::Left if shift => self.pan(-0.2, 0.0),
            KeyCode::Right if shift => self.pan(0.2, 0.0),
            KeyCode::Up if shift => self.pan(0.0, -0.2),
            KeyCode::Down if shift => self.pan(0.0, 0.2),
            KeyCode::Up | KeyCode::Char('k') => self.move_focus(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_focus(1),
            KeyCode::PageUp => self.scroll_log(20),
            KeyCode::PageDown => self.scroll_log(-20),
            KeyCode::Left | KeyCode::Char('h') => self.adjust(-1),
            KeyCode::Right | KeyCode::Char('l') => self.adjust(1),
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(r) = self.focused() {
                    self.activate(r);
                }
            }
            _ => {}
        }
    }

    fn cycle_tab(&mut self, by: usize) {
        let i = Tab::ALL.iter().position(|t| *t == self.tab).unwrap();
        self.tab = Tab::ALL[(i + by) % 3];
    }

    fn scroll_log(&mut self, by: isize) {
        self.log_scroll = self
            .log_scroll
            .saturating_add_signed(by)
            .min(self.logs.len().saturating_sub(1));
    }

    fn move_focus(&mut self, by: isize) {
        if self.tab == Tab::Log {
            return self.scroll_log(-by);
        }
        let rows = self.rows();
        let i = rows
            .iter()
            .position(|r| Some(*r) == self.focused())
            .unwrap_or(0);
        self.set_focus(rows[i.saturating_add_signed(by).min(rows.len() - 1)]);
    }

    fn zoom(&mut self, factor: f64, at: Option<(f64, f64)>) {
        let v = &mut self.view;
        let old = v.zoom;
        v.zoom = (v.zoom * factor).clamp(1.0, MAX_ZOOM);
        // `at` is the pointer relative to the middle of the image, -0.5..0.5.
        if let Some((x, y)) = at {
            let d = 1.0 / old - 1.0 / v.zoom;
            v.center.0 += x * d;
            v.center.1 += y * d;
        }
        self.pan(0.0, 0.0);
    }

    fn pan(&mut self, dx: f64, dy: f64) {
        let v = &mut self.view;
        let half = 0.5 / v.zoom;
        v.center.0 = (v.center.0 + dx / v.zoom).clamp(half, 1.0 - half);
        v.center.1 = (v.center.1 + dy / v.zoom).clamp(half, 1.0 - half);
    }

    fn adjust(&mut self, by: i32) {
        let Some(row) = self.focused() else { return };
        let step = |v: u32, by: i32, max: u32| v.saturating_add_signed(by).min(max);
        let cycle = |i: usize, len: usize| (i as i32 + by).rem_euclid(len as i32) as usize;
        let s = &mut self.settings;
        match row {
            Row::Scale if s.custom_width == 0 => s.scale = step(s.scale, by, 16).max(1),
            Row::Compression => s.compression = step(s.compression, by * 5, 100),
            Row::Format => {
                let i = Format::ALL.iter().position(|f| *f == s.format).unwrap();
                s.format = Format::ALL[cycle(i, 3)];
            }
            Row::Theme => {
                let i = THEMES.iter().position(|t| t.name == s.theme).unwrap_or(0);
                s.theme = THEMES[cycle(i, THEMES.len())].name.into();
            }
            Row::Model => {
                let models = self.models();
                if !models.is_empty() {
                    let i = models.iter().position(|m| *m == self.settings.model);
                    self.settings.model = models[cycle(i.unwrap_or(0), models.len())].clone();
                }
            }
            Row::Batch
            | Row::Double
            | Row::Tta
            | Row::CopyMetadata
            | Row::Overwrite
            | Row::RememberOutput
            | Row::Notifications => self.activate(row),
            _ => {}
        }
    }

    fn open_models(&mut self) {
        let models = self.models();
        if models.is_empty() {
            return self.toast(Level::Error, "No models available.");
        }
        let i = models.iter().position(|m| *m == self.settings.model);
        self.popup = Some(Popup::Models(i.unwrap_or(0)));
    }

    fn activate(&mut self, row: Row) {
        let s = &mut self.settings;
        let edit = |text: String| Some(Popup::Input { row, text });
        let number = |n: u32| if n == 0 { String::new() } else { n.to_string() };
        match row {
            Row::Batch => {
                if !self.busy() {
                    self.clear_input();
                    self.batch = !self.batch;
                }
            }
            Row::Input => self.browse_input(),
            Row::Model => self.open_models(),
            Row::Double => s.double = !s.double,
            Row::Output => self.browse(Purpose::OutputFolder),
            Row::Start => {
                if self.running.is_some() {
                    self.stop();
                } else {
                    self.start();
                }
            }
            Row::Scale if s.custom_width > 0 => {
                self.toast(
                    Level::Info,
                    "Custom output width is on, so the scale is not used.",
                );
            }
            Row::Scale => self.popup = edit(s.scale.to_string()),
            Row::Compression => self.popup = edit(s.compression.to_string()),
            Row::CustomWidth => self.popup = edit(number(s.custom_width)),
            Row::TileSize => self.popup = edit(number(s.tile_size)),
            Row::GpuId => self.popup = edit(s.gpu_id.clone()),
            Row::Tta => s.tta = !s.tta,
            Row::CopyMetadata => {
                s.copy_metadata = !s.copy_metadata;
                if s.copy_metadata && s.format != Format::Jpg {
                    self.toast(
                        Level::Info,
                        "JPG is recommended for the best metadata compatibility.",
                    );
                }
            }
            Row::Overwrite => s.overwrite = !s.overwrite,
            Row::RememberOutput => s.remember_output = !s.remember_output,
            Row::Notifications => s.notifications = !s.notifications,
            Row::CustomModels => self.browse(Purpose::ModelsFolder),
            Row::Format | Row::Theme => self.adjust(1),
            Row::Reset => self.popup = Some(Popup::ConfirmReset),
        }
    }

    fn popup_key(&mut self, key: KeyEvent, ctrl: bool) {
        let Some(popup) = &mut self.popup else { return };
        if key.code == KeyCode::Esc {
            self.popup = None;
            return;
        }
        match popup {
            Popup::Browser(b) => match key.code {
                KeyCode::Up => b.move_by(-1),
                KeyCode::Down => b.move_by(1),
                KeyCode::PageUp => b.move_by(-10),
                KeyCode::PageDown => b.move_by(10),
                KeyCode::Home => b.move_by(isize::MIN + 1),
                KeyCode::End => b.move_by(isize::MAX),
                KeyCode::Left => b.up(),
                KeyCode::Backspace => b.backspace(),
                KeyCode::Char('u') if ctrl => b.query.clear(),
                KeyCode::Enter | KeyCode::Right => self.confirm_browser(),
                KeyCode::Char(c) if !ctrl => b.push(&c.to_string()),
                _ => {}
            },
            Popup::Models(i) => match key.code {
                KeyCode::Up | KeyCode::Char('k') => *i = i.saturating_sub(1),
                KeyCode::Down | KeyCode::Char('j') => {
                    let i = *i + 1;
                    if i < self.models().len() {
                        self.popup = Some(Popup::Models(i));
                    }
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    let i = *i;
                    self.pick_model(i);
                }
                _ => {}
            },
            Popup::Input { row, text } => match key.code {
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Char('u') if ctrl => text.clear(),
                KeyCode::Char(c) if !ctrl && accepts(*row, c) => text.push(c),
                KeyCode::Enter => {
                    let (row, text) = (*row, text.clone());
                    match self.set_value(row, &text) {
                        Ok(()) => self.popup = None,
                        Err(e) => self.toast(Level::Error, e),
                    }
                }
                _ => {}
            },
            Popup::ConfirmReset => {
                if key.code == KeyCode::Char('y') {
                    self.settings = Settings::default();
                    if !self.models().contains(&self.settings.model) {
                        self.settings.model = self.models().first().cloned().unwrap_or_default();
                    }
                    self.view.side_by_side = false;
                    self.toast(Level::Info, "Upscayl has been reset.");
                }
                self.popup = None;
            }
            Popup::Help => self.popup = None,
        }
    }

    fn confirm_browser(&mut self) {
        if let Some(Popup::Browser(b)) = &mut self.popup
            && let Some(path) = b.confirm()
        {
            let purpose = b.purpose;
            self.popup = None;
            self.picked(purpose, path);
        }
    }

    fn pick_model(&mut self, i: usize) {
        if let Some(m) = self.models().get(i) {
            self.settings.model = m.clone();
        }
        self.popup = None;
    }

    fn set_value(&mut self, row: Row, text: &str) -> Result<(), String> {
        let range = |min: u32, max: u32| match text.trim().parse::<u32>() {
            Ok(n) if (min..=max).contains(&n) => Ok(n),
            _ => Err(format!("Enter a number from {min} to {max}.")),
        };
        let off = text.is_empty() || text == "0";
        let s = &mut self.settings;
        match row {
            Row::Scale => s.scale = range(1, 16)?,
            Row::Compression => s.compression = range(0, 100)?,
            Row::CustomWidth => s.custom_width = if off { 0 } else { range(1, 100_000)? },
            Row::TileSize => s.tile_size = if off { 0 } else { range(32, 100_000)? },
            Row::GpuId => {
                if !text.is_empty() && text.split(',').any(|p| p.parse::<i32>().is_err()) {
                    return Err("Enter a GPU number such as 0, or several as 0,1.".into());
                }
                s.gpu_id = text.into();
            }
            _ => {}
        }
        Ok(())
    }

    pub fn on_mouse(&mut self, m: MouseEvent) {
        let pos = Position::new(m.column, m.row);
        // Later entries are drawn on top.
        let hit = self
            .hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(pos))
            .copied();
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let Some((rect, hit)) = hit else { return };
                self.drag = Some(hit);
                match hit {
                    Hit::Tab(t) => self.tab = t,
                    Hit::Row(r) => {
                        self.set_focus(r);
                        self.activate(r);
                    }
                    Hit::Item(i) => self.click_item(i),
                    Hit::Stop => self.stop(),
                    Hit::OpenFolder => self.open_output(),
                    Hit::Image | Hit::Track(_) => self.drag_to(rect, hit, m.column),
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(d) = self.drag
                    && let Some((rect, _)) = self.hits.iter().find(|(_, h)| *h == d).copied()
                {
                    self.drag_to(rect, d, m.column);
                }
            }
            MouseEventKind::Up(_) => self.drag = None,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = m.kind == MouseEventKind::ScrollUp;
                match (&mut self.popup, hit) {
                    (Some(Popup::Browser(b)), _) => b.move_by(if up { -3 } else { 3 }),
                    (Some(_), _) => {}
                    (None, Some((r, Hit::Image))) => {
                        let x = (m.column - r.x) as f64 / r.width as f64 - 0.5;
                        let y = (m.row - r.y) as f64 / r.height as f64 - 0.5;
                        self.zoom(if up { 1.25 } else { 0.8 }, Some((x, y)));
                    }
                    _ if self.tab == Tab::Log => self.scroll_log(if up { 3 } else { -3 }),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn click_item(&mut self, i: usize) {
        match &mut self.popup {
            Some(Popup::Browser(b)) => {
                if b.selected == i {
                    self.confirm_browser();
                } else {
                    b.selected = i;
                }
            }
            Some(Popup::Models(_)) => self.pick_model(i),
            _ => {}
        }
    }

    fn drag_to(&mut self, rect: Rect, hit: Hit, column: u16) {
        let last = rect.width.saturating_sub(1).max(1) as f64;
        let x = (column.saturating_sub(rect.x) as f64 / last).clamp(0.0, 1.0);
        match hit {
            Hit::Image if self.upscaled.is_some() && !self.view.side_by_side => self.view.split = x,
            Hit::Track(Row::Scale) if self.settings.custom_width == 0 => {
                self.set_focus(Row::Scale);
                self.settings.scale = 1 + (x * 15.0).round() as u32;
            }
            Hit::Track(Row::Compression) => {
                self.set_focus(Row::Compression);
                self.settings.compression = (x * 100.0).round() as u32;
            }
            _ => {}
        }
    }
}

fn file_size(bytes: u64) -> String {
    match bytes as f64 / 1e6 {
        mb if mb >= 1.0 => format!("{mb:.1} MB"),
        mb => format!("{:.0} kB", (mb * 1000.0).max(1.0)),
    }
}

fn accepts(row: Row, c: char) -> bool {
    c.is_ascii_digit() || (row == Row::GpuId && matches!(c, ',' | '-'))
}

fn spawn_quiet(cmd: &mut Command) -> std::io::Result<()> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Starts the workers for the main preview and for the file browser.
pub fn spawn_previews(driver: Driver, tx: &Sender<Msg>) -> (Sender<Request>, Sender<Request>) {
    (
        preview::spawn(driver.clone(), false, tx.clone(), Msg::Preview),
        preview::spawn(driver, true, tx.clone(), Msg::Thumb),
    )
}

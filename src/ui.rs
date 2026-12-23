//! Drawing. Also records where clickable things are, in `App::hits`.

use std::{path::Path, sync::Arc, time::Duration};

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Margin, Rect, Size},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, BorderType, Clear, Gauge, Paragraph, Wrap},
};

use crate::{
    app::{App, Hit, Level, Popup, Row, Tab},
    browser::{Entry, Purpose},
    engine::MODELS,
    graphics::{Direct, Picture},
};

pub struct Theme {
    pub name: &'static str,
    accent: Color,
    second: Color,
    text: Color,
    dim: Color,
    /// `None` keeps the terminal's own background.
    bg: Option<Color>,
    select: Color,
    error: Color,
    ok: Color,
}

const fn rgb(c: u32) -> Color {
    Color::Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub const THEMES: [Theme; 5] = [
    Theme {
        name: "upscayl",
        accent: rgb(0x8b7cf6),
        second: rgb(0x38bdf8),
        text: rgb(0xe2e8f0),
        dim: rgb(0x8592a8),
        bg: Some(rgb(0x11151f)),
        select: rgb(0x262d42),
        error: rgb(0xf87171),
        ok: rgb(0x4ade80),
    },
    Theme {
        name: "terminal",
        accent: Color::Magenta,
        second: Color::Cyan,
        text: Color::Reset,
        dim: Color::DarkGray,
        bg: None,
        select: Color::DarkGray,
        error: Color::Red,
        ok: Color::Green,
    },
    Theme {
        name: "light",
        accent: rgb(0x6d28d9),
        second: rgb(0x0369a1),
        text: rgb(0x1e293b),
        dim: rgb(0x64748b),
        bg: Some(rgb(0xf8fafc)),
        select: rgb(0xe0e0f5),
        error: rgb(0xb91c1c),
        ok: rgb(0x15803d),
    },
    Theme {
        name: "dracula",
        accent: rgb(0xbd93f9),
        second: rgb(0x8be9fd),
        text: rgb(0xf8f8f2),
        dim: rgb(0x8190c0),
        bg: Some(rgb(0x282a36)),
        select: rgb(0x44475a),
        error: rgb(0xff5555),
        ok: rgb(0x50fa7b),
    },
    Theme {
        name: "nord",
        accent: rgb(0x88c0d0),
        second: rgb(0xa3be8c),
        text: rgb(0xeceff4),
        dim: rgb(0x8c9ab3),
        bg: Some(rgb(0x2e3440)),
        select: rgb(0x434c5e),
        error: rgb(0xd77982),
        ok: rgb(0xa3be8c),
    },
];

const SIDEBAR: u16 = 44;

fn fg(c: Color) -> Style {
    Style::new().fg(c)
}

impl Theme {
    fn block(&self, title: impl Into<String>) -> Block<'static> {
        Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(fg(self.dim))
            .title(Span::styled(
                format!(" {} ", title.into()),
                fg(self.accent).bold(),
            ))
    }
}

/// Shortens text from the left, because the end of a path matters most.
fn tail(s: &str, width: usize) -> String {
    if Span::raw(s).width() <= width {
        return s.into();
    }
    let mut out = String::new();
    for c in s.chars().rev() {
        if Span::raw(format!("{c}{out}")).width() + 1 > width {
            break;
        }
        out.insert(0, c);
    }
    format!("…{out}")
}

fn tilde(p: &Path) -> String {
    match dirs::home_dir().and_then(|h| p.strip_prefix(h).ok().map(|r| r.to_path_buf())) {
        Some(r) if r.as_os_str().is_empty() => "~".into(),
        Some(r) => format!("~/{}", r.display()),
        None => p.display().to_string(),
    }
}

fn duration(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 60 {
        format!("{}m {:02}s", s / 60, s % 60)
    } else {
        format!("{:.1}s", d.as_secs_f64())
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let t = THEMES
        .iter()
        .find(|t| t.name == app.settings.theme)
        .unwrap_or(&THEMES[0]);
    app.hits.clear();
    app.overlay = None;
    let area = f.area();
    let mut base = fg(t.text);
    if let Some(bg) = t.bg {
        base = base.bg(bg);
    }
    f.render_widget(Block::new().style(base), area);
    if area.width < 30 || area.height < 8 {
        f.render_widget(Paragraph::new("Please enlarge the terminal."), area);
        return;
    }

    let [head, body, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(area);
    header(f, app, t, head);

    if app.tab == Tab::Log && area.width < SIDEBAR + 40 {
        log_pane(f, app, t, body);
    } else if area.width >= SIDEBAR + 26 {
        let [side, main] =
            Layout::horizontal([Constraint::Length(SIDEBAR), Constraint::Min(0)]).areas(body);
        sidebar(f, app, t, side);
        main_pane(f, app, t, main);
    } else if app.running.is_some() || (app.outcome.is_some() && app.tab == Tab::Upscayl) {
        // Too narrow for both: progress and results come first.
        main_pane(f, app, t, body);
    } else {
        sidebar(f, app, t, body);
    }

    footer(f, app, t, foot);
    popup(f, app, t, body);
}

fn header(f: &mut Frame, app: &mut App, t: &Theme, area: Rect) {
    let logo = " ▲ Upscayl ";
    f.render_widget(Span::styled(logo, fg(t.accent).bold()), area);
    let mut x = area.x + logo.chars().count() as u16 + 1;
    for (i, tab) in Tab::ALL.into_iter().enumerate() {
        let label = format!(" {} {tab:?} ", i + 1);
        let style = if app.tab == tab {
            fg(t.accent).bg(t.select).bold()
        } else {
            fg(t.dim)
        };
        let r = Rect::new(x, area.y, label.len() as u16, 1).intersection(area);
        f.render_widget(Span::styled(label, style), r);
        app.hits.push((r, Hit::Tab(tab)));
        x += r.width + 1;
    }
}

fn footer(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    if let Some(toast) = &app.toast {
        let c = if toast.level == Level::Error {
            t.error
        } else {
            t.second
        };
        let text = toast.text.replace('\n', " ");
        // Long messages take over the line above as well.
        let width = area.width.saturating_sub(2) as usize;
        let lines = Span::raw(&text).width().div_ceil(width.max(1)).clamp(1, 4) as u16 + 1;
        let lines = if Span::raw(&text).width() <= width {
            1
        } else {
            lines
        };
        let r = Rect::new(
            area.x,
            (area.y + 1).saturating_sub(lines),
            area.width,
            lines,
        );
        f.render_widget(Clear, r);
        f.render_widget(
            Paragraph::new(format!(" {text}"))
                .wrap(Wrap { trim: false })
                .style(fg(c).bg(t.select).bold()),
            r,
        );
        return;
    }
    let keys: &[(&str, &str)] = match (&app.popup, app.tab) {
        (Some(Popup::Browser(_)), _) => &[
            ("↑↓", "move"),
            ("Enter", "open"),
            ("←", "up"),
            ("type", "filter or /path"),
            ("Esc", "cancel"),
        ],
        (Some(_), _) => &[("Enter", "accept"), ("Esc", "cancel")],
        _ if app.running.is_some() => &[("s", "stop"), ("Tab", "tabs"), ("?", "help")],
        (_, Tab::Log) => &[
            ("↑↓", "scroll"),
            ("c", "copy"),
            ("Tab", "tabs"),
            ("?", "help"),
            ("q", "quit"),
        ],
        _ if app.upscaled.is_some() => &[
            ("[ ]", "slider"),
            ("+ -", "zoom"),
            ("Shift+arrows", "pan"),
            ("v", "view"),
            ("f", "folder"),
            ("?", "help"),
            ("q", "quit"),
        ],
        _ => &[
            ("↑↓", "move"),
            ("←→", "change"),
            ("Enter", "select"),
            ("u", "upscayl"),
            ("?", "help"),
            ("q", "quit"),
        ],
    };
    let mut spans = vec![Span::raw(" ")];
    for (k, d) in keys {
        spans.push(Span::styled(*k, fg(t.accent).bold()));
        spans.push(Span::styled(format!(" {d}  "), fg(t.dim)));
    }
    f.render_widget(Line::from(spans), area);
}

// ---- sidebar ----

struct Item {
    line: Line<'static>,
    row: Option<Row>,
    /// Column and width of a slider track within the line.
    track: Option<(u16, u16)>,
}

fn sidebar(f: &mut Frame, app: &mut App, t: &Theme, area: Rect) {
    let block = t.block(format!("{:?}", app.tab));
    let inner = block.inner(area).inner(Margin::new(1, 0));
    f.render_widget(block, area);
    if app.tab == Tab::Log {
        return info(f, app, t, inner);
    }
    let help = app.focused().map(|r| describe(app, r)).unwrap_or_default();
    let help_height = if inner.height >= 16 { 5 } else { 0 };
    let [list, help_area] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(help_height)]).areas(inner);
    f.render_widget(
        Paragraph::new(vec![
            Line::styled("─".repeat(inner.width as usize), fg(t.dim)),
            Line::styled(help, fg(t.dim)),
        ])
        .wrap(Wrap { trim: true }),
        help_area,
    );

    let items = items(app, t, list.width as usize);
    let focus = items
        .iter()
        .rposition(|i| i.row.is_some() && i.row == app.focused())
        .unwrap_or(0);
    // Keep one line of context below the focused row where possible.
    let height = list.height as usize;
    let skip = (focus + 2)
        .saturating_sub(height)
        .min(items.len().saturating_sub(height));
    for (y, item) in items.into_iter().skip(skip).take(height).enumerate() {
        let r = Rect::new(list.x, list.y + y as u16, list.width, 1);
        let mut line = item.line;
        if let Some(row) = item.row {
            if app.focused() == Some(row) {
                line = line.style(Style::new().bg(t.select));
            }
            app.hits.push((r, Hit::Row(row)));
            if let Some((x, w)) = item.track {
                app.hits
                    .push((Rect::new(r.x + x, r.y, w, 1), Hit::Track(row)));
            }
        }
        f.render_widget(line, r);
    }
}

fn items(app: &App, t: &Theme, width: usize) -> Vec<Item> {
    let s = &app.settings;
    let mut v: Vec<Item> = vec![];
    let plain = |line: Line<'static>| Item {
        line,
        row: None,
        track: None,
    };
    let blank = || plain(Line::default());
    let heading = |a: &str, b: &str| {
        plain(Line::from(vec![
            Span::styled(a.to_string(), fg(t.second).bold()),
            Span::styled(format!("  {b}"), fg(t.dim)),
        ]))
    };
    let field = |row: Row, label: &str, value: String, set: bool| {
        let room = width.saturating_sub(Span::raw(label).width() + 3);
        let value = tail(&value, room);
        let pad = width.saturating_sub(Span::raw(label).width() + Span::raw(&value).width() + 2);
        Item {
            line: Line::from(vec![
                Span::raw(format!(" {label}")),
                Span::raw(" ".repeat(pad)),
                Span::styled(value, fg(if set { t.accent } else { t.dim })),
                Span::raw(" "),
            ]),
            row: Some(row),
            track: None,
        }
    };
    let toggle = |row: Row, label: &str, on: bool| {
        field(row, label, if on { "● on" } else { "○ off" }.into(), on)
    };
    let slider = |row: Row, label: &str, value: String, frac: f64, on: bool| {
        let w = width.saturating_sub(label.len() + value.len() + 4).min(20);
        let pos = (frac * w.saturating_sub(1) as f64).round() as usize;
        let pad = width.saturating_sub(label.len() + value.len() + w + 3);
        let c = if on { t.accent } else { t.dim };
        Item {
            line: Line::from(vec![
                Span::raw(format!(" {label}{}", " ".repeat(pad))),
                Span::styled("━".repeat(pos), fg(c)),
                Span::styled("●", fg(c)),
                Span::styled("─".repeat(w.saturating_sub(pos + 1)), fg(t.dim)),
                Span::styled(format!(" {value} "), fg(c)),
            ]),
            row: Some(row),
            track: Some(((1 + label.len() + pad) as u16, w as u16)),
        }
    };

    if app.tab == Tab::Upscayl {
        v.push(toggle(Row::Batch, "Batch Upscayl", app.batch));
        v.push(blank());
        v.push(heading(
            "Step 1",
            if app.batch {
                "Select Folder"
            } else {
                "Select Image"
            },
        ));
        let name = app.input.as_ref().map(|p| {
            p.file_name()
                .map_or(p.display().to_string(), |n| n.to_string_lossy().into())
        });
        v.push(field(
            Row::Input,
            if app.batch { "Folder" } else { "Image" },
            name.unwrap_or("select…".into()),
            app.input.is_some(),
        ));
        v.push(blank());
        v.push(heading("Step 2", "Select AI Model"));
        v.push(field(Row::Model, "Model", model_name(&s.model), true));
        if !app.batch {
            v.push(toggle(Row::Double, "Double Upscayl", s.double));
        }
        if s.custom_width > 0 {
            v.push(field(
                Row::Scale,
                "Image Scale",
                format!("off: width is {}px", s.custom_width),
                false,
            ));
        } else {
            let warn = if s.scale >= 6 { "!" } else { "" };
            v.push(slider(
                Row::Scale,
                "Image Scale",
                format!("{}x{warn}", s.scale),
                (s.scale - 1) as f64 / 15.0,
                true,
            ));
        }
        v.push(blank());
        v.push(heading("Step 3", "Set Output Folder"));
        v.push(field(
            Row::Output,
            "Folder",
            app.output_dir
                .as_deref()
                .map_or("same as the input".into(), tilde),
            app.output_dir.is_some(),
        ));
        v.push(blank());
        let info = match (app.dims, app.output_size()) {
            (Some((w, h)), Some((ow, oh))) => format!("{w}x{h} to {ow}x{oh}"),
            _ if app.batch && app.input.is_some() => format!("{} images", app.batch_count),
            _ => String::new(),
        };
        v.push(heading("Step 4", &info));
        let label = if app.running.is_some() {
            "■ Stop"
        } else {
            "▲ Upscayl"
        };
        let on = app.focused() == Some(Row::Start);
        let color = if app.running.is_some() {
            t.error
        } else {
            t.accent
        };
        let style = if on {
            fg(t.bg.unwrap_or(Color::Black)).bg(color).bold()
        } else {
            fg(color).bold()
        };
        v.push(Item {
            line: Line::styled(format!("{label:^width$}"), style),
            row: Some(Row::Start),
            track: None,
        });
        return v;
    }

    let auto = |n: u32, unit: &str, zero: &str| {
        if n == 0 {
            zero.to_string()
        } else {
            format!("{n}{unit}")
        }
    };
    v.push(heading("Output", ""));
    v.push(field(
        Row::Format,
        "Save image as",
        format!("‹ {} ›", s.format.ext().to_uppercase()),
        true,
    ));
    v.push(slider(
        Row::Compression,
        "Compression",
        format!("{}%", s.compression),
        s.compression as f64 / 100.0,
        s.compression > 0,
    ));
    v.push(field(
        Row::CustomWidth,
        "Custom output width",
        auto(s.custom_width, "px", "off"),
        s.custom_width > 0,
    ));
    v.push(blank());
    v.push(heading("Engine", ""));
    v.push(field(
        Row::TileSize,
        "Custom tile size",
        auto(s.tile_size, "", "auto"),
        s.tile_size > 0,
    ));
    let gpu = if s.gpu_id.is_empty() {
        "auto"
    } else {
        &s.gpu_id
    };
    v.push(field(
        Row::GpuId,
        "GPU ID",
        gpu.into(),
        !s.gpu_id.is_empty(),
    ));
    v.push(toggle(Row::Tta, "TTA mode", s.tta));
    v.push(blank());
    v.push(heading("Behaviour", ""));
    v.push(toggle(
        Row::CopyMetadata,
        "Copy image metadata",
        s.copy_metadata,
    ));
    v.push(toggle(
        Row::Overwrite,
        "Overwrite previous upscale",
        s.overwrite,
    ));
    v.push(toggle(
        Row::RememberOutput,
        "Save output folder",
        s.remember_output,
    ));
    v.push(toggle(Row::Notifications, "Notifications", s.notifications));
    v.push(field(
        Row::CustomModels,
        "Custom models",
        s.custom_models.as_deref().map_or("select…".into(), tilde),
        s.custom_models.is_some(),
    ));
    v.push(field(Row::Theme, "Theme", format!("‹ {} ›", s.theme), true));
    v.push(field(Row::Reset, "Reset Upscayl", String::new(), false));
    v
}

fn model_name(id: &str) -> String {
    MODELS
        .iter()
        .find(|m| m.id == id)
        .map_or(id, |m| m.name)
        .to_string()
}

fn describe(app: &App, row: Row) -> String {
    match row {
        Row::Batch => "Upscayl all images in a folder at once.",
        Row::Input => "Browse, drop a file on the terminal, or press Ctrl+V to paste an image.",
        Row::Model => {
            return MODELS
                .iter()
                .find(|m| m.id == app.settings.model)
                .map_or("Custom model.", |m| m.desc)
                .into();
        }
        Row::Double => "Run Upscayl twice on the image. This takes much longer, above all with scales over 4x.",
        Row::Scale if app.settings.scale >= 6 => {
            "Above 4x the image is only resized, without AI. This scale may cause performance issues on some devices!"
        }
        Row::Scale => "Anything above 4x (except with Double Upscayl) only resizes the image and does not use AI.",
        Row::Output => {
            return app
                .output_dir
                .as_ref()
                .map_or("Defaults to the folder of the input.".into(), |p| tilde(p));
        }
        Row::Start => "Start upscaling. You can also press u.",
        Row::Format => "PNG is lossless. JPG and WebP give smaller files.",
        Row::Compression => "PNG compression is lossless and can be slow. JPG and WebP compression loses quality.",
        Row::CustomWidth => "Output width in pixels. The height follows. This overrides the scale. 0 turns it off.",
        Row::TileSize => "Size of the pieces the image is processed in, at least 32. Lower it if the GPU runs out of memory. 0 is automatic.",
        Row::GpuId => {
            return if app.gpus.is_empty() {
                "Number of the GPU to use. Leave empty for automatic.".into()
            } else {
                format!("Empty is automatic. Found: {}", app.gpus.join(", "))
            };
        }
        Row::Tta => "Test Time Augmentation: fewer artifacts, but 8 times slower.",
        Row::CopyMetadata => "Keep EXIF data, such as date and rotation. Needs exiftool.",
        Row::Overwrite => "Process an image again even if its result already exists.",
        Row::RememberOutput => "Remember the output folder between sessions.",
        Row::Notifications => "Send a desktop notification when done.",
        Row::CustomModels => "Folder with your own NCNN models: a .param and a .bin file for each.",
        Row::Theme => "Colours of the interface.",
        Row::Reset => "Restore all settings and statistics to their defaults.",
    }
    .into()
}

fn info(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let mut lines = vec![];
    let mut add = |k: &str, v: String| {
        lines.push(Line::styled(k.to_string(), fg(t.dim)));
        lines.push(Line::raw(format!("  {v}")));
    };
    add(
        "System",
        format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
    );
    for g in &app.gpus {
        add("GPU", g.clone());
    }
    if let Ok(e) = &app.engine {
        add("Engine", tilde(&e.bin));
        add("Models", tilde(&e.models));
    }
    add("Preview graphics", app.graphics.clone());
    let s = &app.settings.stats;
    add(
        "Total Upscayls",
        format!(
            "{} ({} image, {} double, {} batch)",
            s.total, s.image, s.double, s.batch
        ),
    );
    if s.total > 0 {
        add(
            "Average time",
            duration(Duration::from_secs_f64(s.average_secs.max(0.0))),
        );
        add(
            "Last duration",
            duration(Duration::from_secs_f64(s.last_secs.max(0.0))),
        );
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

// ---- main pane ----

fn main_pane(f: &mut Frame, app: &mut App, t: &Theme, area: Rect) {
    if app.tab == Tab::Log {
        return log_pane(f, app, t, area);
    }
    if app.running.is_some() {
        return progress(f, app, t, area);
    }
    if let (Err(e), None) = (&app.engine, &app.input) {
        let text = vec![
            Line::styled(e.clone(), fg(t.error).bold()),
            Line::default(),
            Line::raw("Install Upscayl from https://upscayl.org, or point to its files with"),
            Line::raw("--engine <upscayl-bin> and --models <folder>."),
        ];
        return message(f, t, area, "Engine missing", text);
    }
    if app.input.is_none() {
        let (title, what) = if app.batch {
            (
                "Select a Folder",
                "All PNG, JPG, JPEG, JFIF and WEBP images in it will be upscayled.",
            )
        } else {
            (
                "Select an Image",
                "Select or drop a PNG, JPG, JPEG, JFIF or WEBP image.",
            )
        };
        let text = vec![
            Line::styled("▲", fg(t.accent).bold()),
            Line::styled(title, fg(t.text).bold()),
            Line::default(),
            Line::raw(what),
            Line::styled("o  browse     Ctrl+V  paste from the clipboard", fg(t.dim)),
        ];
        return message(f, t, area, "Preview", text);
    }
    if app.batch {
        return batch_pane(f, app, t, area);
    }
    image_pane(f, app, t, area);
}

fn message(f: &mut Frame, t: &Theme, area: Rect, title: &str, lines: Vec<Line>) {
    let block = t.block(title);
    let inner = block.inner(area);
    f.render_widget(block, area);
    // Word wrap can need one line more than the width alone suggests.
    let width = (inner.width as usize).max(1);
    let rows = |l: &Line| match l.width() {
        w if w <= width => 1,
        w => w.div_ceil(width) + 1,
    };
    let h = (lines.iter().map(rows).sum::<usize>() as u16).min(inner.height);
    let p = Paragraph::new(lines)
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true });
    let y = inner.y + (inner.height - h) / 2;
    f.render_widget(p, Rect::new(inner.x, y, inner.width, h));
}

fn image_pane(f: &mut Frame, app: &mut App, t: &Theme, area: Rect) {
    let done = app.upscaled.is_some();
    let title = match (done, app.view.side_by_side) {
        (false, _) => "Original",
        (true, false) => "Slider View",
        (true, true) => "Side by Side",
    };
    let mut block = t.block(title);
    if app.view.zoom > 1.0 {
        block = block.title_top(
            Line::styled(format!(" {:.0}% ", app.view.zoom * 100.0), fg(t.second)).right_aligned(),
        );
    }
    let inner = block.inner(area);
    f.render_widget(block, area);
    let [labels, pic, status] = Layout::vertical([
        Constraint::Length(done as u16),
        Constraint::Min(0),
        Constraint::Length(done as u16),
    ])
    .areas(inner);
    app.view.area = Size::new(pic.width, pic.height);

    if done {
        f.render_widget(Line::styled(" Original", fg(t.dim)), labels);
        f.render_widget(
            Line::styled("Upscayled ", fg(t.accent).bold()).right_aligned(),
            labels,
        );
        if let (Some(p), Some(o)) = (&app.upscaled, &app.outcome) {
            let time = format!("  {}", duration(o.elapsed));
            let room = (status.width as usize).saturating_sub(time.len() + 4);
            f.render_widget(
                Line::from(vec![
                    Span::styled(" ✔ ", fg(t.ok).bold()),
                    Span::raw(tail(&tilde(p), room)),
                    Span::styled(time, fg(t.dim)),
                ]),
                status,
            );
            app.hits.push((status, Hit::OpenFolder));
        }
    }
    if let Some(e) = &app.preview_error {
        f.render_widget(
            Paragraph::new(e.as_str())
                .style(fg(t.dim))
                .wrap(Wrap { trim: true }),
            pic,
        );
    } else if let Some((image, size)) = &app.frame {
        let (w, h) = (size.width.min(pic.width), size.height.min(pic.height));
        let r = Rect::new(
            pic.x + (pic.width - w) / 2,
            pic.y + (pic.height - h) / 2,
            w,
            h,
        );
        // Terminal graphics cannot sit under a popup on every terminal, so hide them.
        if app.popup.is_none() {
            app.overlay = picture(f, image, r);
        }
        app.hits.push((r, Hit::Image));
    } else {
        f.render_widget(
            Line::styled("Loading…", fg(t.dim)).centered(),
            Rect::new(pic.x, pic.y + pic.height / 2, pic.width, pic.height.min(1)),
        );
    }
}

fn progress(f: &mut Frame, app: &mut App, t: &Theme, area: Rect) {
    let batch = app.batch;
    let Some(r) = &app.running else { return };
    let block = t.block("Upscayling");
    let inner = block.inner(area).inner(Margin::new(2, 0));
    f.render_widget(block, area);
    let status = if r.stopping {
        "Stopping…".into()
    } else if r.converting {
        "Scaling and converting image…".into()
    } else if r.fraction == 0.0 {
        "Hold on…".into()
    } else {
        format!("{:.2}%", r.fraction * 100.0)
    };
    let mut lines = vec![];
    if batch {
        lines.push(Line::styled(
            format!("Batch: image {} of {}", r.item + 1, r.total),
            Style::new().bold(),
        ));
    }
    if r.passes > 1 {
        lines.push(Line::styled(
            format!("Pass {} of {}", r.pass + 1, r.passes),
            Style::new().bold(),
        ));
    }
    lines.push(Line::raw(status));
    lines.push(Line::styled(
        format!(
            "Doing the Upscayl magic… {}",
            duration(Duration::from_secs(r.started.elapsed().as_secs())).replace(".0s", "s")
        ),
        fg(t.dim),
    ));
    let n = lines.len() as u16;
    let [_, text, _, gauge, _, stop, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(n),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(inner);
    f.render_widget(Paragraph::new(lines).centered(), text);
    f.render_widget(
        Gauge::default()
            .ratio(r.overall())
            .use_unicode(true)
            .gauge_style(fg(t.accent).bg(t.select)),
        gauge,
    );
    let label = " ■ Stop (s) ";
    let w = (label.chars().count() as u16).min(stop.width);
    let b = Rect::new(stop.x + (stop.width - w) / 2, stop.y, w, stop.height);
    f.render_widget(Span::styled(label, fg(t.error).bg(t.select).bold()), b);
    app.hits.push((b, Hit::Stop));
}

fn batch_pane(f: &mut Frame, app: &mut App, t: &Theme, area: Rect) {
    let folder = app.input.as_deref().map(tilde).unwrap_or_default();
    let Some(o) = &app.outcome else {
        let text = vec![
            Line::styled("Selected folder:", fg(t.dim)),
            Line::styled(folder, Style::new().bold()),
            Line::raw(format!("{} images", app.batch_count)),
        ];
        return message(f, t, area, "Batch", text);
    };
    let mut lines = vec![
        if o.stopped {
            Line::styled("Stopped", fg(t.second).bold())
        } else if o.failed.is_empty() {
            Line::styled("All done!", fg(t.ok).bold())
        } else {
            Line::styled("Finished with errors", fg(t.error).bold())
        },
        Line::raw(format!(
            "{} upscayled, {} already done, {} failed in {}",
            o.done.len(),
            o.skipped.len(),
            o.failed.len(),
            duration(o.elapsed)
        )),
    ];
    if let Some(d) = app.result_dir() {
        lines.push(Line::raw(tilde(&d)));
        lines.push(Line::default());
        lines.push(Line::styled("f  open the folder", fg(t.accent)));
    }
    let room = (area.height as usize).saturating_sub(lines.len() + 5);
    if !o.failed.is_empty() {
        lines.push(Line::default());
    }
    for (p, e) in o.failed.iter().take(room) {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        lines.push(Line::styled(format!("{name}: {e}"), fg(t.error)));
    }
    if o.failed.len() > room {
        lines.push(Line::styled("More in the log.", fg(t.dim)));
    }
    message(f, t, area, "Batch", lines);
}

fn log_pane(f: &mut Frame, app: &mut App, t: &Theme, area: Rect) {
    let block = t.block("Log");
    let inner = block.inner(area);
    f.render_widget(block, area);
    let h = inner.height as usize;
    app.log_scroll = app.log_scroll.min(app.logs.len().saturating_sub(h));
    let end = app.logs.len() - app.log_scroll;
    let lines: Vec<Line> = app
        .logs
        .range(end.saturating_sub(h)..end)
        .map(|l| {
            let c = if l.contains("Error") || l.contains("FAILED") || l.contains("failed") {
                t.error
            } else if l.starts_with('$') {
                t.dim
            } else {
                t.text
            };
            Line::styled(l.replace('\n', " "), fg(c))
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

// ---- popups ----

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let (w, h) = (w.min(area.width), h.min(area.height));
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

fn frame(f: &mut Frame, t: &Theme, area: Rect, title: &str) -> Rect {
    let mut style = fg(t.text);
    if let Some(bg) = t.bg {
        style = style.bg(bg);
    }
    let block = t.block(title).border_style(fg(t.accent)).style(style);
    let inner = block.inner(area).inner(Margin::new(1, 0));
    f.render_widget(Clear, area);
    f.render_widget(block, area);
    inner
}

const KEYS: &str = "\
↑ ↓ / j k         move
← → / h l         change a value
Enter / Space     select or edit
Tab / 1 2 3       switch tabs
o                 select the image or folder
Ctrl+V            paste an image from the clipboard
m                 choose a model
u                 start upscaling
s / Esc           stop
f                 open the output folder
r                 reset the image

Comparison
v                 slider or side by side
[ ]  or drag      move the slider
+ - 0  or wheel   zoom, reset
Shift+arrows      pan (also H J K L)

Log
c                 copy the log
PgUp PgDn         scroll

q                 quit";

fn popup(f: &mut Frame, app: &mut App, t: &Theme, area: Rect) {
    let Some(popup) = &app.popup else { return };
    // Clicks must not reach what is underneath.
    app.hits.clear();
    match popup {
        Popup::Help => {
            let h = KEYS.lines().count() as u16 + 2;
            let r = frame(f, t, centered(area, 58, h), "Help");
            f.render_widget(Paragraph::new(KEYS), r);
        }
        Popup::ConfirmReset => {
            let r = frame(f, t, centered(area, 52, 5), "Reset Upscayl");
            f.render_widget(
                Paragraph::new("Restore all settings and statistics to their defaults?\ny  yes     any other key  no")
                    .wrap(Wrap { trim: true }),
                r,
            );
        }
        Popup::Input { row, text } => {
            let title = match row {
                Row::Scale => "Image Scale (1 to 16)",
                Row::Compression => "Compression (0 to 100)",
                Row::CustomWidth => "Custom Output Width (0 = off)",
                Row::TileSize => "Custom Tile Size (0 = auto)",
                _ => "GPU ID (empty = auto)",
            };
            let r = frame(f, t, centered(area, 44, 3), title);
            f.render_widget(
                Line::from(vec![
                    Span::raw(text.clone()),
                    Span::styled(" ", Style::new().add_modifier(Modifier::REVERSED)),
                ]),
                r,
            );
        }
        Popup::Models(selected) => {
            let selected = *selected;
            let models = app.models();
            let r = frame(
                f,
                t,
                centered(area, 86, models.len() as u16 * 2 + 2),
                "Select AI Model",
            );
            let per_page = (r.height as usize / 2).max(1);
            let skip = (selected + 1).saturating_sub(per_page);
            for (y, (i, id)) in models
                .iter()
                .enumerate()
                .skip(skip)
                .take(per_page)
                .enumerate()
            {
                let desc = MODELS
                    .iter()
                    .find(|m| m.id == id)
                    .map_or("Custom model", |m| m.desc);
                let mark = if *id == app.settings.model {
                    "●"
                } else {
                    " "
                };
                let mut text = Text::from(vec![
                    Line::styled(format!("{mark} {}", model_name(id)), fg(t.accent).bold()),
                    Line::styled(format!("  {desc}"), fg(t.dim)),
                ]);
                if i == selected {
                    text = text.style(Style::new().bg(t.select));
                }
                let row = Rect::new(r.x, r.y + y as u16 * 2, r.width, 2).intersection(r);
                f.render_widget(text, row);
                app.hits.push((row, Hit::Item(i)));
            }
        }
        Popup::Browser(b) => {
            let images = b.purpose == Purpose::InputImage;
            let r = frame(
                f,
                t,
                centered(
                    area,
                    if images { 130 } else { 90 },
                    area.height.saturating_sub(2),
                ),
                b.purpose.title(),
            );
            let (r, side) = if images && r.width >= 56 {
                let [list, _, side] = Layout::horizontal([
                    Constraint::Percentage(45),
                    Constraint::Length(2),
                    Constraint::Min(0),
                ])
                .areas(r);
                (list, side)
            } else {
                (r, Rect::ZERO)
            };
            let [dir, query, list] = Layout::vertical([
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Min(0),
            ])
            .areas(r);
            f.render_widget(
                Line::styled(
                    tail(&tilde(&b.dir), dir.width as usize),
                    fg(t.second).bold(),
                ),
                dir,
            );
            let hint = if let Some(e) = &b.error {
                Span::styled(e.clone(), fg(t.error))
            } else if b.query.is_empty() {
                Span::styled("type to filter, or a path such as ~/Pictures", fg(t.dim))
            } else {
                Span::styled(
                    tail(&b.query, query.width.saturating_sub(2) as usize),
                    fg(t.text),
                )
            };
            f.render_widget(
                Line::from(vec![Span::styled("› ", fg(t.accent)), hint]),
                query,
            );
            let entries = b.entries();
            if entries.is_empty() {
                f.render_widget(Line::styled("Nothing here.", fg(t.dim)), list);
            }
            let h = list.height as usize;
            let skip = (b.selected + 1).saturating_sub(h);
            for (y, (i, e)) in entries.iter().enumerate().skip(skip).take(h).enumerate() {
                let mut line = match e {
                    Entry::UseThisFolder => Line::styled("✔ Use this folder", fg(t.ok).bold()),
                    Entry::Parent => Line::styled("../", fg(t.dim)),
                    Entry::Dir(n) => Line::styled(format!("{n}/"), fg(t.accent)),
                    Entry::File(n) => Line::raw(n.clone()),
                };
                if i == b.selected {
                    line = line.patch_style(Style::new().bg(t.select).bold());
                }
                let row = Rect::new(list.x, list.y + y as u16, list.width, 1);
                f.render_widget(line, row);
                app.hits.push((row, Hit::Item(i)));
            }
            thumbnail(f, app, t, side);
        }
    }
}

/// Draws an image, or returns it if it has to be placed after the text.
fn picture(f: &mut Frame, image: &Picture, area: Rect) -> Option<(Arc<Direct>, Rect)> {
    match image {
        Picture::Widget(p) => {
            f.render_widget(ratatui_image::Image::new(p), area);
            None
        }
        Picture::Direct(d) => Some((d.clone(), area)),
    }
}

fn thumbnail(f: &mut Frame, app: &mut App, t: &Theme, area: Rect) {
    let [pic, info] = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(area);
    app.thumb.area = pic.as_size();
    if area.is_empty() {
        return;
    }
    let note = |f: &mut Frame, text: &str| {
        let r = Rect::new(pic.x, pic.y + pic.height / 2, pic.width, pic.height.min(3));
        f.render_widget(
            Paragraph::new(text)
                .style(fg(t.dim))
                .centered()
                .wrap(Wrap { trim: true }),
            r.intersection(pic),
        );
    };
    match (&app.thumb.path, &app.thumb.frame) {
        (None, _) => note(f, "Select an image to preview it."),
        (_, None) => note(f, "Loading…"),
        (_, Some(Err(_))) => note(f, "No preview: this image can't be read."),
        (_, Some(Ok((image, size)))) => {
            let r = centered(pic, size.width, size.height);
            app.overlay = picture(f, image, r);
        }
    }
    f.render_widget(
        Line::styled(app.thumb.info.as_str(), fg(t.dim)).centered(),
        info,
    );
}

//! Terminal graphics: which protocol to use, and Kitty's direct placement.
//!
//! Adapted from Yazi's image drivers (https://github.com/sxyazi/yazi),
//! Copyright (c) 2023 sxyazi, MIT licence, see LICENSE-YAZI.
//!
//! `ratatui-image` covers Kitty's Unicode placeholders, Sixel and iTerm2 images,
//! but Konsole handles none of these well. Like Yazi, we place images there
//! directly with the older form of the Kitty protocol. Such images are not part
//! of the text grid, so `Placed` shows and removes them after each draw.

use std::{
    env,
    io::{self, Write},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, RgbaImage};
use ratatui::layout::{Rect, Size};
use ratatui_image::{
    FontSize, Resize,
    picker::{Picker, ProtocolType},
    protocol::Protocol,
};

#[derive(Clone)]
pub enum Driver {
    Widget(Picker),
    Direct(FontSize),
}

/// An image encoded for the terminal.
pub enum Picture {
    Widget(Protocol),
    Direct(Arc<Direct>),
}

pub struct Direct {
    id: u32,
    /// Escape sequences that transfer the pixels without showing them.
    upload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Kitty,
    KittyOld,
    Sixel,
    Iterm2,
    Blocks,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "kitty" => Kind::Kitty,
            "kitty-old" => Kind::KittyOld,
            "sixel" => Kind::Sixel,
            "iterm2" => Kind::Iterm2,
            "blocks" => Kind::Blocks,
            _ => return None,
        })
    }

    /// The best protocol for terminals known by their environment variables.
    fn from_env(var: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let set = |name| var(name).is_some_and(|v| !v.is_empty());
        // Multiplexers inherit these variables from a terminal they may hide.
        if set("TMUX") || set("ZELLIJ") || set("STY") {
            return None;
        }
        match var("TERM").unwrap_or_default().as_str() {
            "xterm-kitty" | "xterm-ghostty" => return Some(Kind::Kitty),
            "foot" | "foot-extra" => return Some(Kind::Sixel),
            _ => {}
        }
        match var("TERM_PROGRAM").unwrap_or_default().as_str() {
            "ghostty" => return Some(Kind::Kitty),
            "iTerm.app" | "WezTerm" | "WarpTerminal" | "vscode" | "Tabby" | "Hyper" | "mintty" => {
                return Some(Kind::Iterm2);
            }
            "BlackBox" => return Some(Kind::Sixel),
            _ => {}
        }
        if set("KITTY_WINDOW_ID") || set("GHOSTTY_RESOURCES_DIR") {
            Some(Kind::Kitty)
        } else if set("KONSOLE_VERSION") {
            Some(Kind::KittyOld)
        } else if set("ITERM_SESSION_ID") || set("WEZTERM_EXECUTABLE") {
            Some(Kind::Iterm2)
        } else {
            None
        }
    }
}

impl Driver {
    /// Asks the terminal what it supports. Needs raw mode and an unread stdin.
    pub fn detect(forced: Option<Kind>) -> Self {
        let mut picker = Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks());
        let kind = forced.or_else(|| Kind::from_env(|v| env::var(v).ok()));
        let protocol = match kind {
            Some(Kind::KittyOld) => return Driver::Direct(picker.font_size()),
            Some(Kind::Kitty) => ProtocolType::Kitty,
            Some(Kind::Sixel) => ProtocolType::Sixel,
            Some(Kind::Iterm2) => ProtocolType::Iterm2,
            Some(Kind::Blocks) => ProtocolType::Halfblocks,
            None => return Driver::Widget(picker),
        };
        picker.set_protocol_type(protocol);
        Driver::Widget(picker)
    }

    pub fn name(&self) -> String {
        match self {
            Driver::Widget(p) => format!("{:?}", p.protocol_type()),
            Driver::Direct(_) => "Kitty (direct)".into(),
        }
    }

    pub fn font_size(&self) -> (u32, u32) {
        let f = match self {
            Driver::Widget(p) => p.font_size(),
            Driver::Direct(f) => *f,
        };
        (f.width.max(1) as u32, f.height.max(1) as u32)
    }

    pub fn encode(&self, img: RgbaImage, size: Size) -> Result<Picture, String> {
        match self {
            Driver::Widget(p) => p
                .new_protocol(DynamicImage::ImageRgba8(img), size, Resize::Fit(None))
                .map(Picture::Widget)
                .map_err(|e| e.to_string()),
            Driver::Direct(_) => Ok(Picture::Direct(Arc::new(Direct::new(&img)))),
        }
    }
}

impl Direct {
    fn new(img: &RgbaImage) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // Konsole reads ids as signed numbers, so stay well below 32 bits.
        let id = (std::process::id() % 0xfff) << 12 | NEXT.fetch_add(1, Ordering::Relaxed) & 0xfff;
        let id = id.max(1);
        let (w, h) = img.dimensions();
        // Dropping an unused alpha channel makes the transfer a quarter smaller.
        if img.pixels().all(|p| p.0[3] == 255) {
            let rgb: Vec<u8> = img
                .pixels()
                .flat_map(|p| [p.0[0], p.0[1], p.0[2]])
                .collect();
            Self::encode(id, &rgb, 24, w, h)
        } else {
            Self::encode(id, img.as_raw(), 32, w, h)
        }
    }

    fn encode(id: u32, raw: &[u8], format: u8, w: u32, h: u32) -> Self {
        let mut upload = String::with_capacity(raw.len() / 3 * 4 + raw.len() / 60 + 100);
        // The protocol allows at most 4096 encoded bytes per chunk.
        let mut chunks = raw.chunks(3072).peekable();
        let mut head = format!("q=2,a=t,i={id},f={format},s={w},v={h},");
        while let Some(chunk) = chunks.next() {
            let more = chunks.peek().is_some() as u8;
            upload += &format!("\x1b_G{head}m={more};");
            STANDARD.encode_string(chunk, &mut upload);
            upload += "\x1b\\";
            head.clear();
        }
        Self {
            id,
            upload: upload.into_bytes(),
        }
    }
}

/// The directly placed image currently on screen.
#[derive(Default)]
pub struct Placed(Option<(u32, Rect)>);

impl Placed {
    /// Makes `want` the only image on screen. Call after drawing the text.
    pub fn sync(
        &mut self,
        out: &mut impl Write,
        want: Option<(Arc<Direct>, Rect)>,
    ) -> io::Result<()> {
        let target = want.as_ref().map(|(d, r)| (d.id, *r));
        if target == self.0 {
            return Ok(());
        }
        let old = std::mem::replace(&mut self.0, target);
        if let Some((image, at)) = want {
            if old.is_none_or(|(id, _)| id != image.id) {
                out.write_all(&image.upload)?;
            }
            // Save the cursor, place the image without moving it, restore it.
            write!(
                out,
                "\x1b7\x1b[{};{}H\x1b_Gq=2,a=p,i={},p=1,C=1\x1b\\\x1b8",
                at.y + 1,
                at.x + 1,
                image.id
            )?;
        }
        // Removing the old image last avoids flicker.
        if let Some((id, _)) = old
            && target.is_none_or(|(new, _)| new != id)
        {
            write!(out, "\x1b_Gq=2,a=d,d=I,i={id}\x1b\\")?;
        }
        out.flush()
    }

    /// Removes the image so that the next `sync` sends it again, for when the
    /// terminal was resized and may have dropped or moved it.
    pub fn clear(&mut self, out: &mut impl Write) -> io::Result<()> {
        self.sync(out, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(vars: &[(&str, &str)]) -> Option<Kind> {
        Kind::from_env(|n| {
            let (_, v) = vars.iter().find(|(k, _)| *k == n)?;
            Some(v.to_string())
        })
    }

    #[test]
    fn terminals_are_recognised() {
        let konsole = ("KONSOLE_VERSION", "261200");
        assert_eq!(kind(&[konsole]), Some(Kind::KittyOld));
        assert_eq!(kind(&[konsole, ("TMUX", "/tmp/x")]), None);
        assert_eq!(kind(&[("TERM", "xterm-kitty")]), Some(Kind::Kitty));
        assert_eq!(kind(&[("TERM_PROGRAM", "WezTerm")]), Some(Kind::Iterm2));
        assert_eq!(kind(&[("TERM", "xterm-256color")]), None);
    }

    #[test]
    fn images_are_replaced_and_removed() {
        let a = Arc::new(Direct::new(&RgbaImage::from_pixel(
            60,
            60,
            image::Rgba([1, 2, 3, 255]),
        )));
        let b = Arc::new(Direct::new(&RgbaImage::new(2, 2)));
        let text = String::from_utf8(a.upload.clone()).unwrap();
        assert_eq!(text.matches("\x1b_G").count(), 4); // 60*60*3 bytes in 3072 byte chunks
        assert!(text.contains("f=24,s=60,v=60,m=1;") && text.contains("\x1b_Gm=0;"));
        assert!(b.upload.starts_with(b"\x1b_Gq=2,a=t,i="));

        let mut placed = Placed::default();
        let mut run = |want| {
            let mut out = vec![];
            placed.sync(&mut out, want).unwrap();
            String::from_utf8(out).unwrap()
        };
        let at = Rect::new(4, 2, 6, 3);
        let first = run(Some((a.clone(), at)));
        assert!(first.contains("\x1b[3;5H") && !first.contains("a=d"));
        assert_eq!(run(Some((a.clone(), at))), "");
        let second = run(Some((b.clone(), at)));
        assert!(second.ends_with(&format!("a=d,d=I,i={}\x1b\\", a.id)));
        assert!(run(None).contains(&format!("d=I,i={}", b.id)));
        assert_eq!(run(None), "");
    }
}

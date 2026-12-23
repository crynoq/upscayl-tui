//! Persistent settings and usage statistics.

use std::{fs, path::PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const DEFAULT_MODEL: &str = "upscayl-standard-4x";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Png,
    Jpg,
    Webp,
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Png, Format::Jpg, Format::Webp];

    pub fn ext(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpg => "jpg",
            Format::Webp => "webp",
        }
    }

    /// Largest width or height the file format can store.
    pub fn max_side(self) -> Option<u64> {
        match self {
            Format::Png => None,
            Format::Jpg => Some(65_500),
            Format::Webp => Some(16_383),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub model: String,
    pub double: bool,
    pub scale: u32,
    pub format: Format,
    pub compression: u32,
    /// Output width in pixels. 0 means "use the scale instead".
    pub custom_width: u32,
    /// 0 means automatic.
    pub tile_size: u32,
    pub gpu_id: String,
    pub tta: bool,
    pub copy_metadata: bool,
    pub overwrite: bool,
    pub remember_output: bool,
    pub notifications: bool,
    pub custom_models: Option<PathBuf>,
    pub theme: String,
    pub side_by_side: bool,
    pub output_dir: Option<PathBuf>,
    pub last_dir: Option<PathBuf>,
    pub stats: Stats,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub total: u64,
    pub image: u64,
    pub double: u64,
    pub batch: u64,
    pub average_secs: f64,
    pub last_secs: f64,
}

impl Stats {
    pub fn record(&mut self, secs: f64, batch: bool, double: bool) {
        self.average_secs =
            (self.average_secs * self.total as f64 + secs) / (self.total + 1) as f64;
        self.last_secs = secs;
        self.total += 1;
        match (batch, double) {
            (true, _) => self.batch += 1,
            (_, true) => self.double += 1,
            _ => self.image += 1,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            model: DEFAULT_MODEL.into(),
            double: false,
            scale: 4,
            format: Format::Png,
            compression: 0,
            custom_width: 0,
            tile_size: 0,
            gpu_id: String::new(),
            tta: false,
            copy_metadata: false,
            overwrite: false,
            remember_output: false,
            notifications: true,
            custom_models: None,
            theme: "upscayl".into(),
            side_by_side: false,
            output_dir: None,
            last_dir: None,
            stats: Stats::default(),
        }
    }
}

pub fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("upscayl-tui/settings.json"))
}

impl Settings {
    pub fn load() -> Result<Self> {
        let Some(path) = path() else {
            return Ok(Self::default());
        };
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e).with_context(|| path.display().to_string()),
        };
        let mut s: Self =
            serde_json::from_str(&text).with_context(|| path.display().to_string())?;
        s.scale = s.scale.clamp(1, 16);
        s.compression = s.compression.min(100);
        if s.tile_size < 32 {
            s.tile_size = 0;
        }
        Ok(s)
    }

    pub fn save(&self) -> Result<()> {
        let path = path().context("no config directory")?;
        fs::create_dir_all(path.parent().unwrap())?;
        let mut data = self.clone();
        if !data.remember_output {
            data.output_dir = None;
        }
        // Write then rename, so a crash cannot leave a half-written file.
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(&data)?)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

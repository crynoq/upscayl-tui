//! Finds and drives `upscayl-bin`, the NCNN/Vulkan engine that Upscayl ships.
//!
//! The engine exits with status 0 even when it fails, so success is decided from
//! its stderr output and from the file it leaves behind.

use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    time::{Duration, Instant},
};

use crate::settings::{Format, Settings};

pub const IMAGE_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "jfif", "webp"];

pub struct ModelInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
}

pub const MODELS: [ModelInfo; 7] = [
    ModelInfo {
        id: "upscayl-standard-4x",
        name: "Upscayl Standard",
        desc: "Suitable for most images.",
    },
    ModelInfo {
        id: "upscayl-lite-4x",
        name: "Upscayl Lite",
        desc: "Suitable for most images. High-speed upscaling with minimal quality loss.",
    },
    ModelInfo {
        id: "high-fidelity-4x",
        name: "High Fidelity",
        desc: "For all kinds of images with a focus on realistic details and smooth textures.",
    },
    ModelInfo {
        id: "remacri-4x",
        name: "Remacri (Non-Commercial)",
        desc: "For natural images. Added sharpness and detail. No commercial use.",
    },
    ModelInfo {
        id: "ultramix-balanced-4x",
        name: "Ultramix (Non-Commercial)",
        desc: "For natural images with a balance of sharpness and detail.",
    },
    ModelInfo {
        id: "ultrasharp-4x",
        name: "Ultrasharp (Non-Commercial)",
        desc: "For natural images with a focus on sharpness.",
    },
    ModelInfo {
        id: "digital-art-4x",
        name: "Digital Art",
        desc: "For digital art and illustrations.",
    },
];

#[derive(Clone, Debug)]
pub struct Engine {
    pub bin: PathBuf,
    pub models: PathBuf,
}

impl Engine {
    /// Explicit paths win, then environment variables, then known install locations.
    pub fn find(bin: Option<PathBuf>, models: Option<PathBuf>) -> Result<Self, String> {
        let bin = bin.or_else(|| std::env::var_os("UPSCAYL_BIN").map(Into::into));
        let models = models.or_else(|| std::env::var_os("UPSCAYL_MODELS").map(Into::into));
        let exe = format!("upscayl-bin{}", std::env::consts::EXE_SUFFIX);

        let mut roots: Vec<PathBuf> = [
            "/usr/share/upscayl",
            "/usr/lib/upscayl",
            "/usr/lib/upscayl/resources",
            "/opt/Upscayl/resources",
            "/opt/upscayl/resources",
            "/var/lib/flatpak/app/org.upscayl.Upscayl/current/active/files/upscayl/resources",
            "/Applications/Upscayl.app/Contents/Resources",
            "C:\\Program Files\\Upscayl\\resources",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        if let Some(d) = dirs::data_local_dir() {
            roots.push(d.join("upscayl"));
            roots.push(
                d.join("flatpak/app/org.upscayl.Upscayl/current/active/files/upscayl/resources"),
            );
            roots.push(d.join("Programs/Upscayl/resources"));
        }

        let bin = match bin {
            Some(b) if b.is_file() => b,
            Some(b) => return Err(format!("Engine not found at {}", b.display())),
            None => std::env::var_os("PATH")
                .iter()
                .flat_map(std::env::split_paths)
                .map(|d| d.join(&exe))
                .chain(roots.iter().map(|r| r.join("bin").join(&exe)))
                .find(|p| p.is_file())
                .ok_or("The Upscayl engine (upscayl-bin) was not found.")?,
        };
        let has_models = |d: &Path| !list_models(d).is_empty();
        let models = match models {
            Some(m) if has_models(&m) => m,
            Some(m) => return Err(format!("No models found in {}", m.display())),
            None => bin
                .canonicalize()
                .ok()
                .and_then(|b| Some(b.parent()?.parent()?.join("models")))
                .into_iter()
                .chain(roots.iter().map(|r| r.join("models")))
                .find(|p| has_models(p))
                .ok_or("The Upscayl models folder was not found.")?,
        };
        // The engine resolves relative model paths against its own folder.
        let abs = |p: PathBuf| std::path::absolute(&p).unwrap_or(p);
        Ok(Self {
            bin: abs(bin),
            models: abs(models),
        })
    }

    /// Lists GPUs. An out-of-range GPU id makes the engine print them and quit.
    pub fn gpus(&self) -> Vec<String> {
        let out = Command::new(&self.bin)
            .args(["-i", "none.png", "-o", "none.png", "-g", "999", "-m"])
            .arg(&self.models)
            .stdin(Stdio::null())
            .output();
        let Ok(out) = out else { return vec![] };
        let mut gpus = vec![];
        for line in String::from_utf8_lossy(&out.stderr).lines() {
            if let Some((gpu, _)) = line.strip_prefix('[').and_then(|l| l.split_once(']'))
                && !gpus.iter().any(|g| g == gpu)
            {
                gpus.push(gpu.to_string());
            }
        }
        gpus
    }
}

/// Model names in `dir` that have both a `.param` and a `.bin` file.
pub fn list_models(dir: &Path) -> Vec<String> {
    let files: HashSet<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    let mut models: Vec<String> = files
        .iter()
        .filter_map(|f| f.strip_suffix(".param"))
        .filter(|m| files.contains(&format!("{m}.bin")))
        .map(Into::into)
        .collect();
    models.sort();
    models
}

/// The scale a model natively produces, taken from its name.
pub fn model_scale(model: &str) -> u32 {
    let m = model.to_lowercase();
    if m.contains("x2") || m.contains("2x") {
        2
    } else if m.contains("x3") || m.contains("3x") {
        3
    } else {
        4
    }
}

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| IMAGE_EXTS.contains(&e.to_lowercase().as_str()))
}

pub fn images_in(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_image(p) && p.is_file())
        .collect();
    v.sort();
    Ok(v)
}

pub fn dimensions(path: &Path) -> image::ImageResult<(u32, u32)> {
    image::ImageReader::open(path)?
        .with_guessed_format()?
        .into_dimensions()
}

/// Everything about a run that does not depend on the individual image.
#[derive(Clone, Debug)]
pub struct Params {
    pub model: String,
    pub models_dir: PathBuf,
    pub scale: u32,
    pub custom_width: u32,
    pub format: Format,
    pub compression: u32,
    pub tile_size: u32,
    pub gpu_id: String,
    pub tta: bool,
    pub double: bool,
    pub copy_metadata: bool,
    pub overwrite: bool,
}

impl Params {
    pub fn new(s: &Settings, models_dir: PathBuf, batch: bool) -> Self {
        Self {
            model: s.model.clone(),
            models_dir,
            scale: s.scale,
            custom_width: s.custom_width,
            format: s.format,
            compression: s.compression,
            tile_size: s.tile_size,
            gpu_id: s.gpu_id.clone(),
            tta: s.tta,
            double: s.double && !batch,
            copy_metadata: s.copy_metadata,
            overwrite: s.overwrite,
        }
    }

    fn size_tag(&self) -> String {
        if self.custom_width > 0 {
            format!("{}px", self.custom_width)
        } else {
            format!("{}x", self.scale)
        }
    }

    pub fn output_size(&self, (w, h): (u32, u32)) -> (u64, u64) {
        let (w, h) = (w as u64, h as u64);
        if self.custom_width > 0 {
            let cw = self.custom_width as u64;
            return (cw, (cw as f64 * h as f64 / w.max(1) as f64).round() as u64);
        }
        let s = self.scale as u64;
        let s = if self.double { s * s } else { s };
        (w * s, h * s)
    }

    pub fn single_output(&self, input: &Path, dir: &Path) -> PathBuf {
        let mut name = input.file_stem().unwrap_or_default().to_os_string();
        let double = if self.double { "double_" } else { "" };
        name.push(format!(
            "_upscayl_{double}{}_{}.{}",
            self.size_tag(),
            self.model,
            self.format.ext()
        ));
        dir.join(name)
    }

    pub fn batch_dir(&self, dir: &Path) -> PathBuf {
        dir.join(format!(
            "upscayl_{}_{}_{}",
            self.format.ext(),
            self.model,
            self.size_tag()
        ))
    }

    /// Pairs inputs with outputs. If two inputs share a stem (`a.png`, `a.jpg`),
    /// later ones keep their full name (`a.jpg.png`) so nothing is overwritten.
    pub fn batch_items(&self, inputs: &[PathBuf], out_dir: &Path) -> Vec<(PathBuf, PathBuf)> {
        let mut used: HashSet<OsString> = HashSet::new();
        inputs
            .iter()
            .map(|input| {
                let with_ext = |base: &OsStr| {
                    let mut n = base.to_os_string();
                    n.push(format!(".{}", self.format.ext()));
                    n
                };
                let mut name = with_ext(input.file_stem().unwrap_or_default());
                while !used.insert(name.to_ascii_lowercase()) {
                    let full = with_ext(input.file_name().unwrap_or_default());
                    name = if used.contains(&full.to_ascii_lowercase()) {
                        with_ext(&name)
                    } else {
                        full
                    };
                }
                (input.clone(), out_dir.join(name))
            })
            .collect()
    }

    fn args(&self, input: &Path, output: &Path, pass: Pass) -> Vec<OsString> {
        let mut a: Vec<OsString> = vec!["-i".into(), input.into(), "-o".into(), output.into()];
        let mut opt = |flag: &str, value: String| {
            a.push(flag.into());
            a.push(value.into());
        };
        if self.custom_width == 0 && model_scale(&self.model) != self.scale {
            opt("-s", self.scale.to_string());
        }
        opt("-n", self.model.clone());
        if !self.gpu_id.is_empty() {
            opt("-g", self.gpu_id.clone());
        }
        if self.tile_size > 0 {
            opt("-t", self.tile_size.to_string());
        }
        if pass == Pass::Intermediate {
            opt("-f", "png".into());
        } else {
            opt("-f", self.format.ext().into());
            opt("-c", self.compression.to_string());
            if self.custom_width > 0 {
                opt("-w", self.custom_width.to_string());
            }
            if self.tta {
                a.push("-x".into());
            }
        }
        a.push("-m".into());
        a.push(self.models_dir.clone().into());
        a
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pass {
    /// First half of a double upscayl, kept as lossless PNG.
    Intermediate,
    Final,
}

pub enum Event {
    Log(String),
    Progress {
        item: usize,
        pass: usize,
        fraction: f64,
    },
    /// The engine reached 100% or is resizing: no more percentages will come.
    Converting,
    Finished(Outcome),
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub done: Vec<PathBuf>,
    pub skipped: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
    pub metadata_errors: Vec<String>,
    pub stopped: bool,
    pub elapsed: Duration,
}

#[derive(Default)]
pub struct Control {
    stop: AtomicBool,
    child: Mutex<Option<Child>>,
}

impl Control {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.kill();
    }

    fn kill(&self) {
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

pub struct Job {
    pub engine: Engine,
    pub params: Params,
    pub items: Vec<(PathBuf, PathBuf)>,
}

/// Deletes a temporary file when dropped, whatever the reason.
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl Job {
    /// Runs every item. Blocks, so call it from its own thread.
    pub fn run(&self, ctl: &Control, emit: &dyn Fn(Event)) {
        let start = Instant::now();
        let mut out = Outcome::default();
        for (i, (input, output)) in self.items.iter().enumerate() {
            if ctl.stopped() {
                break;
            }
            emit(Event::Progress {
                item: i,
                pass: 0,
                fraction: 0.0,
            });
            if output.exists() && !self.params.overwrite {
                emit(Event::Log(format!(
                    "Already upscayled: {}",
                    output.display()
                )));
                out.skipped.push(output.clone());
                continue;
            }
            match self.run_item(i, input, output, ctl, emit) {
                Ok(meta) => {
                    emit(Event::Log(format!("Saved {}", output.display())));
                    out.done.push(output.clone());
                    out.metadata_errors.extend(meta);
                }
                Err(_) if ctl.stopped() => break,
                Err(e) => {
                    emit(Event::Log(format!("FAILED {}: {e}", input.display())));
                    let fatal = is_config_error(&e);
                    out.failed.push((input.clone(), e));
                    if fatal {
                        break; // Every other image would fail the same way.
                    }
                }
            }
        }
        out.stopped = ctl.stopped();
        out.elapsed = start.elapsed();
        emit(Event::Finished(out));
    }

    /// Returns a metadata error, if any; the image itself is fine in that case.
    fn run_item(
        &self,
        item: usize,
        input: &Path,
        output: &Path,
        ctl: &Control,
        emit: &dyn Fn(Event),
    ) -> Result<Option<String>, String> {
        let p = &self.params;
        let dims = dimensions(input).map_err(|e| format!("Couldn't read the image: {e}"))?;
        let (w, h) = p.output_size(dims);
        if let Some(max) = p.format.max_side()
            && w.max(h) > max
        {
            return Err(format!(
                "The result would be {w}x{h}, but {} allows at most {max} pixels per side. Use PNG or a smaller scale.",
                p.format.ext().to_uppercase()
            ));
        }

        // Work in hidden temporary files next to the target, then rename: a failed or
        // stopped run never leaves a partial image or damages an existing one.
        let dir = output.parent().unwrap_or(Path::new("."));
        let tag = format!(".upscayl-{}-{item}", std::process::id());
        let result = Temp(dir.join(format!("{tag}.{}", p.format.ext())));
        if p.double {
            let first = Temp(dir.join(format!("{tag}-pass1.png")));
            self.run_pass(
                p.args(input, &first.0, Pass::Intermediate),
                &first.0,
                item,
                0,
                ctl,
                emit,
            )?;
            self.run_pass(
                p.args(&first.0, &result.0, Pass::Final),
                &result.0,
                item,
                1,
                ctl,
                emit,
            )?;
        } else {
            self.run_pass(
                p.args(input, &result.0, Pass::Final),
                &result.0,
                item,
                0,
                ctl,
                emit,
            )?;
        }

        let mut meta = None;
        if p.copy_metadata {
            emit(Event::Log("Copying metadata".into()));
            if let Err(e) = copy_metadata(input, &result.0) {
                emit(Event::Log(format!("Metadata error: {e}")));
                meta = Some(e);
            }
        }
        fs::rename(&result.0, output)
            .map_err(|e| format!("Couldn't write {}: {e}", output.display()))?;
        Ok(meta)
    }

    fn run_pass(
        &self,
        args: Vec<OsString>,
        output: &Path,
        item: usize,
        pass: usize,
        ctl: &Control,
        emit: &dyn Fn(Event),
    ) -> Result<(), String> {
        emit(Event::Log(format!(
            "$ {} {args:?}",
            self.engine.bin.display()
        )));
        emit(Event::Progress {
            item,
            pass,
            fraction: 0.0,
        });
        let stderr = {
            // Spawn under the lock so that stop() cannot slip in between.
            let mut slot = ctl.child.lock().unwrap();
            if ctl.stopped() {
                return Err("Stopped".into());
            }
            let mut child = Command::new(&self.engine.bin)
                .args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| format!("Couldn't start the engine: {e}"))?;
            let stderr = child.stderr.take().unwrap();
            *slot = Some(child);
            stderr
        };

        let mut error: Option<String> = None;
        let mut success = false;
        for line in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line);
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(pct) = line.strip_suffix('%').and_then(|n| n.parse::<f64>().ok()) {
                emit(Event::Progress {
                    item,
                    pass,
                    fraction: (pct / 100.0).clamp(0.0, 1.0),
                });
                if pct >= 100.0 {
                    emit(Event::Converting);
                }
                continue;
            }
            emit(Event::Log(line.to_string()));
            if line.contains("Error") || line.contains("failed") {
                if error.is_none() {
                    let msg = line.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
                    error = Some(msg.strip_prefix("Error: ").unwrap_or(msg).to_string());
                    ctl.kill();
                }
            } else if line.contains("Resizing") {
                emit(Event::Converting);
            } else if line.contains("Successful") {
                success = true;
            }
        }
        let child = ctl.child.lock().unwrap().take();
        let status = child.map(|mut c| c.wait());
        if ctl.stopped() {
            return Err("Stopped".into());
        }
        if let Some(e) = error {
            // Seen with Upscayl Lite on small transparent images.
            if e.starts_with("vk") {
                return Err(format!(
                    "GPU error ({e}). Try another model or a smaller tile size"
                ));
            }
            return Err(e);
        }
        if !success || !fs::metadata(output).is_ok_and(|m| m.len() > 0) {
            let status = match status {
                Some(Ok(s)) => s.to_string(),
                _ => "unknown status".into(),
            };
            return Err(format!(
                "The engine quit without producing an image ({status})"
            ));
        }
        Ok(())
    }
}

/// Errors caused by settings or the GPU rather than by one particular image.
fn is_config_error(e: &str) -> bool {
    [
        "Invalid GPU",
        "Invalid tile size",
        "fopen",
        "start the engine",
    ]
    .iter()
    .any(|s| e.contains(s))
}

fn copy_metadata(from: &Path, to: &Path) -> Result<(), String> {
    let out = Command::new("exiftool")
        .args(["-q", "-overwrite_original", "-tagsFromFile"])
        .arg(from)
        .arg(to)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "exiftool is not installed".to_string(),
            _ => e.to_string(),
        })?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Starts `job` on a new thread and forwards its events to `tx`.
pub fn spawn<T: Send + 'static>(
    job: Job,
    tx: Sender<T>,
    wrap: fn(Event) -> T,
) -> (Arc<Control>, std::thread::JoinHandle<()>) {
    let ctl = Arc::new(Control::default());
    let c = ctl.clone();
    let handle = std::thread::spawn(move || {
        job.run(&c, &|e| {
            let _ = tx.send(wrap(e));
        })
    });
    (ctl, handle)
}

#[cfg(test)]
mod tests;

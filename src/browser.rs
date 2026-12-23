//! File and folder picker.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::engine::{is_image, list_models};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    InputImage,
    InputFolder,
    OutputFolder,
    ModelsFolder,
}

impl Purpose {
    pub fn title(self) -> &'static str {
        match self {
            Purpose::InputImage => "Select Image",
            Purpose::InputFolder => "Select Folder",
            Purpose::OutputFolder => "Set Output Folder",
            Purpose::ModelsFolder => "Select Custom Models Folder",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    UseThisFolder,
    Parent,
    Dir(String),
    File(String),
}

pub struct Browser {
    pub purpose: Purpose,
    pub dir: PathBuf,
    /// What the user typed: a filter, or a path if it starts with `/` or `~`.
    pub query: String,
    pub selected: usize,
    pub error: Option<String>,
    all: Vec<Entry>,
}

pub fn expand_home(s: &str) -> PathBuf {
    match (s.strip_prefix('~'), dirs::home_dir()) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
            home.join(rest.trim_start_matches('/'))
        }
        _ => s.into(),
    }
}

impl Browser {
    pub fn new(purpose: Purpose, start: &Path) -> Self {
        let mut b = Self {
            purpose,
            dir: PathBuf::new(),
            query: String::new(),
            selected: 0,
            error: None,
            all: vec![],
        };
        let mut start = start;
        while !start.is_dir() {
            match start.parent() {
                Some(p) => start = p,
                None => break,
            }
        }
        b.enter(start.to_path_buf());
        b
    }

    fn enter(&mut self, dir: PathBuf) {
        let previous = std::mem::replace(&mut self.dir, dir);
        self.query.clear();
        self.error = None;
        let (mut dirs, mut files) = (vec![], vec![]);
        match fs::read_dir(&self.dir) {
            Ok(rd) => {
                for e in rd.flatten() {
                    let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
                    if path.is_dir() {
                        dirs.push(name);
                    } else if self.purpose == Purpose::InputImage && is_image(&path) {
                        files.push(name);
                    }
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        dirs.sort_by_key(|n| n.to_lowercase());
        files.sort_by_key(|n| n.to_lowercase());
        self.all.clear();
        if self.purpose != Purpose::InputImage {
            self.all.push(Entry::UseThisFolder);
        }
        if self.dir.parent().is_some() {
            self.all.push(Entry::Parent);
        }
        self.all.extend(dirs.into_iter().map(Entry::Dir));
        self.all.extend(files.into_iter().map(Entry::File));
        // When going up, keep the folder we came from selected.
        let came_from = (previous.parent() == Some(&self.dir))
            .then(|| {
                previous
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .flatten();
        let entries = self.entries();
        self.selected = came_from
            .and_then(|n| entries.iter().position(|e| *e == Entry::Dir(n.clone())))
            .or_else(|| entries.iter().position(|e| *e != Entry::Parent))
            .unwrap_or(0);
    }

    fn is_path_query(&self) -> bool {
        self.query.starts_with('~') || Path::new(&self.query).is_absolute()
    }

    /// Entries matching the filter. Hidden ones appear only if the filter starts with a dot.
    pub fn entries(&self) -> Vec<Entry> {
        let q = if self.is_path_query() {
            String::new()
        } else {
            self.query.to_lowercase()
        };
        self.all
            .iter()
            .filter(|e| match e {
                Entry::UseThisFolder | Entry::Parent => q.is_empty(),
                Entry::Dir(n) | Entry::File(n) => {
                    (q.starts_with('.') || !n.starts_with('.')) && n.to_lowercase().contains(&q)
                }
            })
            .cloned()
            .collect()
    }

    /// The image under the cursor, or the one whose path was typed.
    pub fn selected_image(&self) -> Option<PathBuf> {
        if self.purpose != Purpose::InputImage {
            return None;
        }
        if self.is_path_query() {
            let path = expand_home(self.query.trim());
            return (is_image(&path) && path.is_file()).then_some(path);
        }
        match self.entries().into_iter().nth(self.selected)? {
            Entry::File(n) => Some(self.dir.join(n)),
            _ => None,
        }
    }

    pub fn move_by(&mut self, delta: isize) {
        let len = self.entries().len();
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(len.saturating_sub(1));
    }

    pub fn push(&mut self, s: &str) {
        self.query.extend(s.chars().filter(|c| !c.is_control()));
        self.selected = 0;
        self.error = None;
    }

    pub fn backspace(&mut self) {
        if self.query.pop().is_none() {
            self.up();
        }
        self.error = None;
    }

    pub fn up(&mut self) {
        if let Some(p) = self.dir.parent() {
            self.enter(p.to_path_buf());
        }
    }

    /// Opens the selection. Returns a path once the user has made a final choice.
    pub fn confirm(&mut self) -> Option<PathBuf> {
        if self.is_path_query() {
            let path = expand_home(self.query.trim());
            if path.is_dir() {
                self.enter(path);
            } else if self.purpose == Purpose::InputImage && path.is_file() {
                return Some(path);
            } else {
                self.error = Some(format!("Not found: {}", path.display()));
            }
            return None;
        }
        match self.entries().get(self.selected)?.clone() {
            Entry::UseThisFolder => {
                if self.purpose == Purpose::ModelsFolder && list_models(&self.dir).is_empty() {
                    self.error =
                        Some("No models here: each needs a .param and a .bin file.".into());
                    return None;
                }
                Some(self.dir.clone())
            }
            Entry::Parent => {
                self.up();
                None
            }
            Entry::Dir(n) => {
                self.enter(self.dir.join(n));
                None
            }
            Entry::File(n) => Some(self.dir.join(n)),
        }
    }
}

/// Extracts a path from text a terminal pastes when a file is dropped on it:
/// plain, quoted, backslash-escaped, or a `file://` URL.
pub fn parse_dropped(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    let line = text.lines().next()?.trim();
    if let Some(url) = line.strip_prefix("file://") {
        return Some(percent_decode(url).into());
    }
    let raw = expand_home(line);
    if raw.exists() {
        return Some(raw);
    }
    let word = first_shell_word(line);
    if let Some(url) = word.strip_prefix("file://") {
        return Some(percent_decode(url).into());
    }
    let path = expand_home(&word);
    path.is_absolute().then_some(path)
}

fn first_shell_word(s: &str) -> String {
    let mut out = String::new();
    let mut quote = None;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '\'' | '"') => quote = Some(c),
            (None | Some('"'), '\\') => out.extend(chars.next()),
            (None, c) if c.is_whitespace() => break,
            _ => out.push(c),
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| b.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_paths() {
        let want = Some(PathBuf::from("/x/it's a.png"));
        assert_eq!(parse_dropped(r"'/x/it'\''s a.png' "), want);
        assert_eq!(parse_dropped(r"/x/it\'s\ a.png"), want);
        assert_eq!(parse_dropped("\"/x/it's a.png\""), want);
        assert_eq!(parse_dropped("file:///x/it%27s%20a.png\r\n"), want);
        assert_eq!(parse_dropped("hello world"), None);
        assert_eq!(parse_dropped(""), None);
    }

    #[test]
    fn browse_filter_and_pick() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir(t.path().join("sub")).unwrap();
        for f in ["cat.png", "dog.JPG", "notes.txt", ".hidden.png"] {
            fs::write(t.path().join(f), "").unwrap();
        }
        let mut b = Browser::new(Purpose::InputImage, t.path());
        let names = |b: &Browser| b.entries();
        assert_eq!(
            names(&b),
            [
                Entry::Parent,
                Entry::Dir("sub".into()),
                Entry::File("cat.png".into()),
                Entry::File("dog.JPG".into())
            ]
        );
        assert_eq!(b.selected_image(), None); // A folder is selected first.
        b.push("DOG");
        assert_eq!(b.selected_image(), Some(t.path().join("dog.JPG")));
        assert_eq!(b.confirm(), Some(t.path().join("dog.JPG")));

        let mut b = Browser::new(Purpose::OutputFolder, t.path());
        b.push("sub");
        assert_eq!(b.confirm(), None);
        assert_eq!(b.confirm(), Some(t.path().join("sub")));
        b.backspace();
        assert_eq!(b.dir, t.path());
        assert_eq!(b.entries()[b.selected], Entry::Dir("sub".into()));

        let mut b = Browser::new(Purpose::ModelsFolder, t.path());
        assert_eq!(b.confirm(), None);
        assert!(b.error.is_some());
    }
}

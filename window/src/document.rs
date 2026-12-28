//! The file being edited: how it is read from disk and written back unchanged
//! apart from the user's own edits. Knows nothing about the interface.

use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

const BOM: &str = "\u{feff}";

/// Larger files are refused rather than freezing the window.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
        }
    }
}

/// Everything about a file that the editor's text does not carry.
#[derive(Clone, Debug)]
pub struct Document {
    pub path: Option<PathBuf>,
    pub line_ending: LineEnding,
    bom: bool,
    /// The file's modification time when we last read or wrote it.
    seen: Option<SystemTime>,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            path: None,
            line_ending: if cfg!(windows) {
                LineEnding::Crlf
            } else {
                LineEnding::Lf
            },
            bom: false,
            seen: None,
        }
    }
}

impl Document {
    /// Read a file, returning its text with `\n` line endings.
    ///
    /// Anything that could not be written back faithfully is refused.
    pub fn open(path: &Path) -> io::Result<(Self, String)> {
        let refuse = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why.to_string());

        let file = fs::File::open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(refuse("This is not a regular file."));
        }
        if meta.len() > MAX_BYTES {
            return Err(refuse("This file is larger than 64 MB."));
        }
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.contains(&0) {
            return Err(refuse("This looks like a binary file, not text."));
        }
        let raw = String::from_utf8(bytes)
            .map_err(|_| refuse("This file is not UTF-8 text, so saving it could damage it."))?;

        let bom = raw.starts_with(BOM);
        let body = raw.strip_prefix(BOM).unwrap_or(&raw);
        let crlf = body.matches("\r\n").count();
        let lf = body.matches('\n').count() - crlf;
        if body.matches('\r').count() != crlf {
            return Err(refuse(
                "This file uses old Mac line endings, which are not supported yet.",
            ));
        }
        if crlf > 0 && lf > 0 {
            return Err(refuse(
                "This file mixes Windows and Linux line endings, which is not supported yet.",
            ));
        }
        let line_ending = if crlf > 0 {
            LineEnding::Crlf
        } else if lf > 0 {
            LineEnding::Lf
        } else {
            Self::default().line_ending
        };

        let text = if crlf > 0 {
            body.replace("\r\n", "\n")
        } else {
            body.to_string()
        };
        let document = Self {
            path: Some(path.to_path_buf()),
            line_ending,
            bom,
            seen: meta.modified().ok(),
        };
        Ok((document, text))
    }

    /// Whether another program changed or removed the file since we last saw it.
    pub fn changed_on_disk(&self) -> bool {
        let Some(path) = &self.path else {
            return false;
        };
        fs::metadata(path).and_then(|m| m.modified()).ok() != self.seen
    }

    /// Write the text to `path`, restoring the file's line endings and BOM.
    ///
    /// The new content first goes to a file next to the target, so a full disk
    /// is found before the original is touched. The original is then rewritten
    /// in place, which keeps its permissions, including on WSL paths.
    pub fn save(&mut self, path: &Path, text: &str) -> io::Result<()> {
        let mut out = String::with_capacity(text.len() + 3);
        if self.bom {
            out.push_str(BOM);
        }
        // Pasted text can carry its own endings; make the whole file consistent.
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        match self.line_ending {
            LineEnding::Lf => out.push_str(&text),
            LineEnding::Crlf => out.push_str(&text.replace('\n', "\r\n")),
        }

        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".aria-{}.tmp", std::process::id()));
        let spare = path.with_file_name(name);
        let staged = write_synced(
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&spare)?,
            &out,
        );
        if let Err(error) = staged {
            let _ = fs::remove_file(&spare);
            return Err(error);
        }

        let target = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path);
        let target = match target {
            Ok(target) => target,
            // The original is untouched, so the spare copy has no use.
            Err(error) => {
                let _ = fs::remove_file(&spare);
                return Err(error);
            }
        };
        target
            .set_len(0)
            .and_then(|()| write_synced(target, &out))
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("{error} A full copy was kept at {}.", spare.display()),
                )
            })?;
        let _ = fs::remove_file(&spare);

        self.path = Some(path.to_path_buf());
        self.seen = fs::metadata(path).and_then(|m| m.modified()).ok();
        Ok(())
    }

    pub fn name(&self) -> String {
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".into())
    }
}

fn write_synced(mut file: fs::File, text: &str) -> io::Result<()> {
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("aria-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn file(&self, bytes: &[u8]) -> PathBuf {
            let path = self.0.join("a.txt");
            fs::write(&path, bytes).unwrap();
            path
        }
        fn count(&self) -> usize {
            fs::read_dir(&self.0).unwrap().count()
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn untouched_files_round_trip_byte_for_byte() {
        let dir = Dir::new("round-trip");
        for bytes in [
            &b""[..],
            b"one",
            b"one\ntwo\n",
            b"one\r\ntwo\r\n",
            b"\xef\xbb\xbfone\r\ntwo",
            "h\u{e9}llo \u{1f600}\n".as_bytes(),
        ] {
            let path = dir.file(bytes);
            let (mut doc, text) = Document::open(&path).unwrap();
            assert!(!text.contains('\r') && !text.starts_with(BOM));
            doc.save(&path, &text).unwrap();
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        assert_eq!(dir.count(), 1, "no spare files are left behind");
    }

    #[test]
    fn a_shorter_save_leaves_no_old_text() {
        let dir = Dir::new("shorter");
        let path = dir.file(b"a long line\r\n");
        let (mut doc, _) = Document::open(&path).unwrap();
        doc.save(&path, "x\ny\r\nz").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"x\r\ny\r\nz");
    }

    #[test]
    fn refuses_what_it_cannot_write_back() {
        let dir = Dir::new("refuse");
        for bytes in [&b"a\0b"[..], b"\xff\xfe", b"a\r\nb\nc", b"a\rb"] {
            assert!(Document::open(&dir.file(bytes)).is_err());
        }
        assert!(Document::open(&dir.0).is_err());
        assert!(Document::open(&dir.0.join("missing")).is_err());
    }

    #[test]
    fn notices_changes_made_elsewhere() {
        let dir = Dir::new("changed");
        let path = dir.file(b"one");
        let (mut doc, _) = Document::open(&path).unwrap();
        assert!(!doc.changed_on_disk());
        let later = SystemTime::now() + std::time::Duration::from_secs(5);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(later)
            .unwrap();
        assert!(doc.changed_on_disk());
        doc.save(&path, "two").unwrap();
        assert!(!doc.changed_on_disk());
        fs::remove_file(&path).unwrap();
        assert!(doc.changed_on_disk());
    }
}

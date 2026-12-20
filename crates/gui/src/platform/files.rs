//! Categorized downloads shared by the save path and the Files screen.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Category {
    #[default]
    All,
    Images,
    Videos,
    Audio,
    Documents,
    Stickers,
    Other,
}

impl Category {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Images,
        Self::Videos,
        Self::Audio,
        Self::Documents,
        Self::Stickers,
        Self::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All files",
            Self::Images => "Images",
            Self::Videos => "Videos",
            Self::Audio => "Audio",
            Self::Documents => "Documents",
            Self::Stickers => "Stickers",
            Self::Other => "Other",
        }
    }

    pub fn of(path: &Path) -> Self {
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if extension == "webp"
            && path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| stem.starts_with("sticker-"))
        {
            return Self::Stickers;
        }
        match extension.as_str() {
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "heif" | "avif" | "svg"
            | "tif" | "tiff" => Self::Images,
            "mp4" | "mov" | "webm" | "mkv" | "avi" | "m4v" | "3gp" => Self::Videos,
            "mp3" | "m4a" | "ogg" | "opus" | "wav" | "flac" | "aac" => Self::Audio,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "csv"
            | "rtf" | "odt" | "ods" | "epub" => Self::Documents,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub category: Category,
    pub size: u64,
    pub modified: Option<std::time::SystemTime>,
}

pub fn root() -> Result<PathBuf, String> {
    imp::root()
}

pub fn include_exports(entries: &mut Vec<Entry>, paths: impl IntoIterator<Item = PathBuf>) {
    let mut seen: std::collections::HashSet<_> = entries.iter().map(|e| e.path.clone()).collect();
    for path in paths {
        if !seen.insert(path.clone()) {
            continue;
        }
        let Ok(meta) = path.symlink_metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Some(name) = path.file_name() else {
            continue;
        };
        entries.push(Entry {
            name: name.to_string_lossy().into_owned(),
            category: Category::of(&path),
            size: meta.len(),
            modified: meta.modified().ok(),
            path,
        });
    }
}

pub fn scan() -> Result<Vec<Entry>, String> {
    imp::scan()
}

/// The person's Downloads folder, where one-click downloads go.
///
/// # Errors
///
/// No home folder could be found.
pub fn downloads() -> Result<PathBuf, String> {
    imp::downloads()
}

/// Export an existing cache file without racing another transfer of the same name.
/// The exclusive create claims the name before copying a single byte.
#[cfg(not(target_family = "wasm"))]
pub fn copy_unique(folder: &Path, source: &Path) -> std::io::Result<PathBuf> {
    let name = source
        .file_name()
        .ok_or(std::io::ErrorKind::InvalidInput)?
        .to_string_lossy();
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, Some(extension)),
        _ => (name.as_ref(), None),
    };
    let mut input = std::fs::File::open(source)?;
    std::fs::create_dir_all(folder)?;
    for n in 0..10_000 {
        let path = match (n, extension) {
            (0, _) => folder.join(name.as_ref()),
            (_, Some(ext)) => folder.join(format!("{stem} ({n}).{ext}")),
            (_, None) => folder.join(format!("{stem} ({n})")),
        };
        let mut output = match std::fs::File::create_new(&path) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        };
        if let Err(err) = std::io::copy(&mut input, &mut output).and_then(|_| output.sync_all()) {
            drop(output);
            let _ = std::fs::remove_file(&path);
            return Err(err);
        }
        return Ok(path);
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

pub fn size_label(size: u64) -> String {
    if size >= 1_073_741_824 {
        format!("{:.1} GB", size as f64 / 1_073_741_824.0)
    } else if size >= 1_048_576 {
        format!("{:.1} MB", size as f64 / 1_048_576.0)
    } else {
        format!("{} KB", size.div_ceil(1024))
    }
}

#[cfg(not(target_family = "wasm"))]
mod imp {
    use super::*;

    /// The desktop's own Downloads folder. On Linux that is whatever
    /// `user-dirs.dirs` names, which is translated on a non-English desktop
    /// ("Téléchargements"), so guessing `~/Downloads` would miss it.
    fn user_dirs_download() -> Option<PathBuf> {
        if cfg!(windows) {
            return None;
        }
        let home = std::env::var_os("HOME").filter(|value| !value.is_empty())?;
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(&home).join(".config"));
        let text = std::fs::read_to_string(config.join("user-dirs.dirs")).ok()?;
        parse_user_dirs(&text, &PathBuf::from(home))
    }

    pub(super) fn parse_user_dirs(text: &str, home: &std::path::Path) -> Option<PathBuf> {
        text.lines().find_map(|line| {
            let value = line.trim().strip_prefix("XDG_DOWNLOAD_DIR=")?;
            let value = value.trim().trim_matches('"');
            let path = match value.strip_prefix("$HOME") {
                Some(rest) => home.join(rest.trim_start_matches('/')),
                None => PathBuf::from(value),
            };
            // `$HOME/` alone means "no Downloads folder": the home itself.
            (path.is_absolute() && path != home).then_some(path)
        })
    }

    pub(super) fn downloads() -> Result<PathBuf, String> {
        std::env::var_os("XDG_DOWNLOAD_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(user_dirs_download)
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .filter(|value| !value.is_empty())
                    .map(|value| PathBuf::from(value).join("Downloads"))
            })
            .ok_or_else(|| "The Downloads folder could not be located.".to_string())
    }

    pub(super) fn root() -> Result<PathBuf, String> {
        let base = std::env::var_os("XDG_DOWNLOAD_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(user_dirs_download)
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .filter(|value| !value.is_empty())
                    .map(|value| PathBuf::from(value).join("Downloads"))
            })
            .ok_or_else(|| "The Downloads folder could not be located.".to_string())?;
        Ok(base.join("Velo"))
    }

    pub(super) fn scan() -> Result<Vec<Entry>, String> {
        let root = root()?;
        std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
        let mut entries = Vec::new();
        // Downloads go to Velo's cache, one folder per week; earlier versions
        // saved under Downloads\Velo, which is still listed below.
        if let Some(cache) = crate::platform::download::cache_root()
            && let Ok(weeks) = std::fs::read_dir(&cache)
        {
            for week in weeks.flatten() {
                if week.file_type().is_ok_and(|kind| kind.is_dir()) {
                    read_folder(&week.path(), None, &mut entries)?;
                }
            }
        }
        read_folder(&root, None, &mut entries)?;
        for category in Category::ALL
            .into_iter()
            .filter(|category| *category != Category::All)
        {
            let folder = root.join(category.label());
            if folder.exists() && !folder.is_symlink() {
                read_folder(&folder, Some(category), &mut entries)?;
            }
        }
        Ok(entries)
    }

    fn read_folder(
        folder: &Path,
        category: Option<Category>,
        entries: &mut Vec<Entry>,
    ) -> Result<(), String> {
        for item in std::fs::read_dir(folder).map_err(|error| error.to_string())? {
            let item = item.map_err(|error| error.to_string())?;
            if !item
                .file_type()
                .map_err(|error| error.to_string())?
                .is_file()
            {
                continue;
            }
            let metadata = match item.metadata() {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.to_string()),
            };
            let path = item.path();
            entries.push(Entry {
                category: category.unwrap_or_else(|| Category::of(&path)),
                name: item.file_name().to_string_lossy().into_owned(),
                size: metadata.len(),
                modified: metadata.modified().ok(),
                path,
            });
        }
        Ok(())
    }
}

#[cfg(target_family = "wasm")]
mod imp {
    use super::*;
    pub(super) fn downloads() -> Result<PathBuf, String> {
        root()
    }
    pub(super) fn root() -> Result<PathBuf, String> {
        Err("Your browser manages downloaded files in its Downloads view.".into())
    }
    pub(super) fn scan() -> Result<Vec<Entry>, String> {
        Err("Your browser manages downloaded files in its Downloads view.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exports_include_only_known_existing_files_once() {
        let path = std::env::temp_dir().join(format!("velo-export-{}.jpg", std::process::id()));
        let mut file = std::fs::File::create_new(&path).unwrap();
        std::io::Write::write_all(&mut file, b"test").unwrap();
        drop(file);
        let mut list = Vec::new();
        include_exports(
            &mut list,
            [path.clone(), path.clone(), std::env::temp_dir()],
        );
        std::fs::remove_file(path).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].size, 4);
        assert_eq!(list[0].category, Category::Images);
    }

    #[test]
    fn classifies_by_extension_without_case_or_substring_confusion() {
        assert_eq!(Category::of(Path::new("PHOTO.JPG")), Category::Images);
        assert_eq!(Category::of(Path::new("report.pdf.exe")), Category::Other);
        assert_eq!(Category::of(Path::new("voice.opus")), Category::Audio);
        assert_eq!(Category::of(Path::new("movie.mp4")), Category::Videos);
        assert_eq!(Category::of(Path::new("report.xlsx")), Category::Documents);
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod download_folder_tests {
    #[cfg(unix)]
    use std::path::{Path, PathBuf};

    // Linux's user-dirs file, with Linux paths.
    #[cfg(unix)]
    #[test]
    fn the_desktop_names_its_downloads_folder() {
        let home = Path::new("/home/person");
        let text = "# written by xdg-user-dirs-update\nXDG_DESKTOP_DIR=\"$HOME/Bureau\"\nXDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n";
        assert_eq!(
            super::imp::parse_user_dirs(text, home),
            Some(PathBuf::from("/home/person/Téléchargements"))
        );
        assert_eq!(
            super::imp::parse_user_dirs("XDG_DOWNLOAD_DIR=\"$HOME/\"\n", home),
            None,
            "the home itself means none was set"
        );
    }

    #[test]
    fn a_download_never_overwrites_a_file() {
        let folder = std::env::temp_dir().join(format!("velo-unused-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("report.pdf"), b"x").unwrap();
        std::fs::write(folder.join("report (1).pdf"), b"x").unwrap();
        let source = folder.join("cache").join("report.pdf");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"new file").unwrap();
        let exports = std::thread::scope(|scope| {
            let first = scope.spawn(|| super::copy_unique(&folder, &source).unwrap());
            let second = super::copy_unique(&folder, &source).unwrap();
            [first.join().unwrap(), second]
        });
        assert!(exports.contains(&folder.join("report (2).pdf")));
        assert!(exports.contains(&folder.join("report (3).pdf")));
        assert_eq!(std::fs::read(folder.join("report.pdf")).unwrap(), b"x");
        assert_eq!(std::fs::read(folder.join("report (1).pdf")).unwrap(), b"x");
        for path in exports {
            assert_eq!(std::fs::read(path).unwrap(), b"new file");
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}

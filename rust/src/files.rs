use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    Name,
    Size,
    Date,
}

#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub kind: i32,
}

pub fn kind_of(path: &Path, is_dir: bool) -> i32 {
    if is_dir {
        return 0;
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "heif" | "avif" | "svg" => 2,
        "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" | "aac" | "wma" | "amr" => 3,
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "3gp" | "m4v" | "ts" => 4,
        "apk" | "aab" => 7,
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "jar" => 5,
        "txt" | "md" | "log" | "json" | "xml" | "yaml" | "yml" | "toml" | "ini" | "csv"
        | "html" | "css" | "js" | "rs" | "kt" | "java" | "py" | "c" | "h" | "cpp"
        | "sh" => 6,
        _ => 1,
    }
}

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", bytes)
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

pub fn format_time(time: SystemTime) -> String {
    let secs = match time.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as libc::time_t,
        Err(_) => 0,
    };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::localtime_r(&secs, &mut tm) };
    if ok.is_null() {
        return "—".into();
    }
    format!(
        "{:02}.{:02}.{:04} {:02}:{:02}",
        tm.tm_mday,
        tm.tm_mon + 1,
        tm.tm_year + 1900,
        tm.tm_hour,
        tm.tm_min
    )
}

pub fn entry_subtitle(entry: &Entry) -> String {
    if entry.is_dir {
        "Ordner".into()
    } else {
        let date = entry
            .modified
            .map(format_time)
            .unwrap_or_else(|| "—".into());
        format!("{} · {}", format_size(entry.size), date)
    }
}

fn read_entry(path: PathBuf, name: String) -> Option<Entry> {
    let meta = fs::metadata(&path).or_else(|_| fs::symlink_metadata(&path)).ok()?;
    let is_dir = meta.is_dir();
    Some(Entry {
        name,
        path: path.clone(),
        is_dir,
        size: meta.len(),
        modified: meta.modified().ok(),
        kind: kind_of(&path, is_dir),
    })
}

pub fn list_dir(path: &Path, sort: SortMode) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in fs::read_dir(path)? {
        let Ok(item) = item else { continue };
        let name = item.file_name().to_string_lossy().to_string();
        if let Some(entry) = read_entry(item.path(), name) {
            entries.push(entry);
        }
    }
    sort_entries(&mut entries, sort);
    Ok(entries)
}

pub fn sort_entries(entries: &mut [Entry], mode: SortMode) {
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| match mode {
                SortMode::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortMode::Size => b.size.cmp(&a.size),
                SortMode::Date => b.modified.cmp(&a.modified),
            })
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

pub fn storage_roots() -> Vec<(String, PathBuf)> {
    let mut roots = Vec::new();
    let primary = PathBuf::from("/storage/emulated/0");
    if primary.is_dir() {
        roots.push(("Interner Speicher".to_string(), primary));
    }
    if let Ok(read) = fs::read_dir("/storage") {
        let mut others = Vec::new();
        for item in read.flatten() {
            let name = item.file_name().to_string_lossy().to_string();
            if name == "emulated" || name == "self" || name.starts_with("enc_") {
                continue;
            }
            let path = item.path();
            if path.is_dir() {
                others.push((format!("SD-Karte ({})", name), path));
            }
        }
        others.sort_by(|a, b| a.1.cmp(&b.1));
        roots.extend(others);
    }
    if roots.is_empty() {
        roots.push(("Dateisystem".to_string(), PathBuf::from("/")));
    }
    roots
}

pub fn is_storage_root(path: &Path) -> bool {
    storage_roots().iter().any(|(_, root)| root == path)
}

pub fn free_space(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc == 0 {
        Some(stat.f_bavail as u64 * stat.f_frsize as u64)
    } else {
        None
    }
}

pub fn unique_destination(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let source = Path::new(name);
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| name.to_string());
    let ext = source.extension().map(|e| e.to_string_lossy().to_string());
    for index in 1..2000 {
        let file_name = match &ext {
            Some(ext) => format!("{} ({}).{}", stem, index, ext),
            None => format!("{} ({})", stem, index),
        };
        let path = dir.join(file_name);
        if !path.exists() {
            return path;
        }
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    dir.join(format!("{}-{}", stem, stamp))
}

pub fn copy_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    if meta.is_dir() {
        fs::create_dir_all(dst)?;
        for item in fs::read_dir(src)? {
            let item = item?;
            copy_recursive(&item.path(), &dst.join(item.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(src, dst).map(|_| ())
    }
}

pub fn move_path(src: &Path, dst: &Path) -> io::Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(err) if err.raw_os_error() == Some(libc::EXDEV) => {
            copy_recursive(src, dst)?;
            delete_path(src)
        }
        Err(err) => Err(err),
    }
}

pub fn delete_path(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

pub fn mime_for(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "heic" | "heif" => "image/heic",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mov" => "video/quicktime",
        "3gp" => "video/3gpp",
        "pdf" => "application/pdf",
        "apk" => "application/vnd.android.package-archive",
        "zip" => "application/zip",
        "txt" | "md" | "log" => "text/plain",
        "json" => "application/json",
        "xml" => "application/xml",
        "html" => "text/html",
        _ => "*/*",
    }
}

/// Durchsucht `root` rekursiv. `emit` bekommt wachsende Ergebnislisten,
/// damit die UI während der Suche Treffer anzeigen kann. `generation` bricht
/// veraltete Suchen ab, sobald der Nutzer weiter tippt.
pub fn search_blocking(
    root: &Path,
    query: &str,
    limit: usize,
    generation: u64,
    current_generation: &AtomicU64,
    mut emit: impl FnMut(Vec<Entry>),
) {
    let needle = query.to_lowercase();
    let mut stack = vec![root.to_path_buf()];
    let mut results: Vec<Entry> = Vec::new();
    let mut last_emit = 0usize;

    while let Some(dir) = stack.pop() {
        if current_generation.load(Ordering::Relaxed) != generation {
            return;
        }
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        for item in read.flatten() {
            if current_generation.load(Ordering::Relaxed) != generation {
                return;
            }
            let path = item.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let is_dir = meta.is_dir();
            let name = item.file_name().to_string_lossy().to_string();
            if name.to_lowercase().contains(&needle) {
                if let Some(entry) = read_entry(path.clone(), name) {
                    results.push(entry);
                    if results.len() >= limit {
                        sort_entries(&mut results, SortMode::Name);
                        emit(results);
                        return;
                    }
                }
            }
            if is_dir && !meta.file_type().is_symlink() {
                stack.push(path);
            }
        }
        if results.len() >= last_emit + 24 {
            let mut snapshot = results.clone();
            sort_entries(&mut snapshot, SortMode::Name);
            emit(snapshot);
            last_emit = results.len();
        }
    }

    sort_entries(&mut results, SortMode::Name);
    emit(results);
}

use rayon::prelude::*;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

pub const BUFFER_SIZE: usize = 1024 * 1024; // 1 MB

#[derive(Clone, Debug)]
pub struct Progress {
    pub message: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub finished: bool,
    pub error: Option<String>,
}

impl Progress {
    pub fn new() -> Self {
        Self {
            message: String::new(),
            bytes_done: 0,
            bytes_total: 0,
            finished: false,
            error: None,
        }
    }
}

pub fn copy_file(src: &Path, dst: &Path, progress: &Arc<Mutex<Progress>>) -> io::Result<()> {
    let size = fs::metadata(src)?.len();
    {
        let mut p = progress.lock().unwrap();
        p.bytes_total += size;
        p.message = src.display().to_string();
    }

    let src_file = File::open(src)?;
    let dst_file = File::create(dst)?;
    let mut reader = BufReader::with_capacity(BUFFER_SIZE, src_file);
    let mut writer = BufWriter::with_capacity(BUFFER_SIZE, dst_file);
    let mut buffer = vec![0u8; BUFFER_SIZE];

    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buffer[..n])?;
        let mut p = progress.lock().unwrap();
        p.bytes_done += n as u64;
    }
    writer.flush()?;
    Ok(())
}

pub fn copy_dir_recursive(
    src: &Path,
    dst: &Path,
    progress: &Arc<Mutex<Progress>>,
) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    let entries: Vec<_> = fs::read_dir(src)?
        .collect::<Result<Vec<_>, _>>()?;

    entries.par_iter().try_for_each(|entry| {
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path, progress)?;
        } else {
            copy_file(&src_path, &dst_path, progress)?;
        }
        Ok::<(), io::Error>(())
    })?;
    Ok(())
}

pub fn copy_path(src: &Path, dst_dir: &Path, progress: &Arc<Mutex<Progress>>) -> io::Result<()> {
    let name = src.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "invalid source path")
    })?;
    let dst = dst_dir.join(name);
    if src.is_dir() {
        copy_dir_recursive(src, &dst, progress)
    } else {
        copy_file(src, &dst, progress)
    }
}

pub fn remove_path(path: &Path) -> io::Result<()> {
    if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

pub fn dir_size(path: &Path) -> u64 {
    if path.is_file() {
        return fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    fn walk(dir: &Path, total: &mut u64) {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    walk(&p, total);
                } else if let Ok(m) = fs::metadata(&p) {
                    *total += m.len();
                }
            }
        }
    }
    let mut total = 0u64;
    walk(path, &mut total);
    total
}

#[cfg(unix)]
pub fn free_space(path: &Path) -> Option<u64> {
    use std::ffi::CString;
    let path_str = path.to_string_lossy();
    let c_path = CString::new(path_str.as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let ret = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if ret == 0 {
        Some(stat.f_bavail as u64 * stat.f_frsize as u64)
    } else {
        None
    }
}

#[cfg(not(unix))]
pub fn free_space(_path: &Path) -> Option<u64> {
    None
}

/// Загрузка содержимого директории.
/// Если `show_hidden == false`, файлы и папки, начинающиеся с `.`, игнорируются.
pub fn read_dir_entries(path: &Path, show_hidden: bool) -> io::Result<Vec<crate::FileEntry>> {
    let mut entries: Vec<crate::FileEntry> = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();

        // ИГНОРИРУЕМ СКРЫТЫЕ ФАЙЛЫ (начинающиеся с '.')
        if !show_hidden && name.starts_with('.') {
            continue;
        }

        let meta = entry.metadata().ok();

        let (size, modified) = if let Some(m) = meta {
            let s = if m.is_file() { m.len() } else { 0 };
            let t = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (s, t)
        } else {
            (0, 0)
        };

        let file_type = crate::utils::FileType::from_path(&p);

        entries.push(crate::FileEntry {
            path: p,
            name,
            file_type,
            size,
            modified,
        });
    }

    entries.sort_by(|a, b| {
        let ad = a.file_type == crate::utils::FileType::Dir;
        let bd = b.file_type == crate::utils::FileType::Dir;
        match (ad, bd) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        }
    });
    Ok(entries)
}

use std::path::Path;

/// Форматирование размера файла в человекочитаемый вид.
pub fn format_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;
    const TB: u64 = 1024 * GB;
    if bytes >= TB {
        format!("{:.2} TB", bytes as f64 / TB as f64)
    } else if bytes >= GB {
        format!("{:.2} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.2} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.2} KB", bytes as f64 / KB as f64)
    } else {
        format!("{} B", bytes)
    }
}

/// Тип файла — используется для выбора иконки/цвета.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileType {
    Dir,
    Image,
    Document,
    Archive,
    Audio,
    Video,
    Code,
    File,
}

impl FileType {
    pub fn from_path(path: &Path) -> Self {
        if path.is_dir() {
            return FileType::Dir;
        }
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
        {
            Some(ext) => match ext.as_str() {
                "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tiff" => {
                    FileType::Image
                }
                "pdf" | "doc" | "docx" | "odt" | "txt" | "rtf" | "md" | "tex" => {
                    FileType::Document
                }
                "zip" | "tar" | "gz" | "bz2" | "xz" | "rar" | "7z" | "tgz" | "zst" => {
                    FileType::Archive
                }
                "mp3" | "wav" | "flac" | "ogg" | "aac" | "m4a" | "opus" => FileType::Audio,
                "mp4" | "mkv" | "avi" | "mov" | "webm" | "flv" | "wmv" => FileType::Video,
                "rs" | "py" | "c" | "cpp" | "h" | "hpp" | "js" | "ts" | "html" | "css"
                | "json" | "toml" | "yaml" | "yml" | "xml" | "sh" | "bash" | "go" | "java"
                | "rb" | "lua" | "sql" => FileType::Code,
                _ => FileType::File,
            },
            None => FileType::File,
        }
    }

    /// Текстовая метка иконки (без эмодзи).
    pub fn label(self) -> &'static str {
        match self {
            FileType::Dir => "DIR",
            FileType::Image => "IMG",
            FileType::Document => "DOC",
            FileType::Archive => "ZIP",
            FileType::Audio => "MP3",
            FileType::Video => "VID",
            FileType::Code => "SRC",
            FileType::File => "FILE",
        }
    }

    /// Цвет плашки иконки.
    pub fn color(self) -> egui::Color32 {
        match self {
            FileType::Dir => egui::Color32::from_rgb(220, 180, 60),
            FileType::Image => egui::Color32::from_rgb(100, 180, 220),
            FileType::Document => egui::Color32::from_rgb(180, 180, 230),
            FileType::Archive => egui::Color32::from_rgb(220, 120, 80),
            FileType::Audio => egui::Color32::from_rgb(180, 100, 220),
            FileType::Video => egui::Color32::from_rgb(220, 100, 180),
            FileType::Code => egui::Color32::from_rgb(120, 200, 120),
            FileType::File => egui::Color32::from_rgb(180, 180, 180),
        }
    }
}

/// Обрезка имени файла с многоточием в середине.
pub fn truncate_name(name: &str, max_chars: usize) -> String {
    if name.chars().count() <= max_chars {
        return name.to_string();
    }
    let half = (max_chars.saturating_sub(1)) / 2;
    let start: String = name.chars().take(half).collect();
    let end: String = name.chars().rev().take(half).collect();
    let end: String = end.chars().rev().collect();
    format!("{}..{}", start, end)
}

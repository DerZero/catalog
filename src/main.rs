mod file_ops;
mod utils;

use eframe::egui;
use file_ops::Progress;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use utils::{format_size, truncate_name, FileType};

// ---------------------------------------------------------------------------
// Модели
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClipMode {
    Copy,
    Cut,
}

struct Clipboard {
    paths: Vec<PathBuf>,
    mode: ClipMode,
}

#[derive(Clone)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    pub file_type: FileType,
    pub size: u64,
    pub modified: u64,
}

enum LoadResult {
    Done(Vec<FileEntry>),
    Error(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NewItemType {
    File,
    Directory,
}

enum ContextMenuAction {
    Copy(usize),
    Cut(usize),
    Delete(usize),
    Open(PathBuf),
    OpenTerminalHere,
}

struct NewItemDialog {
    active: bool,
    item_type: NewItemType,
    name: String,
    error: Option<String>,
}

impl NewItemDialog {
    fn new() -> Self {
        Self {
            active: false,
            item_type: NewItemType::File,
            name: String::new(),
            error: None,
        }
    }

    fn open(&mut self, item_type: NewItemType) {
        self.active = true;
        self.item_type = item_type;
        self.name = match item_type {
            NewItemType::File => "new_file.txt".into(),
            NewItemType::Directory => "new_directory".into(),
        };
        self.error = None;
    }
}

struct KeyState {
    tab: bool,
    shift: bool,
    ctrl: bool,
    enter: bool,
    space: bool,
    left: bool,
    right: bool,
    up: bool,
    down: bool,
    delete: bool,
    backspace: bool,
    ctrl_a: bool,
    ctrl_h: bool,
}

// ---------------------------------------------------------------------------
// Приложение
// ---------------------------------------------------------------------------

struct App {
    current_dir: PathBuf,
    history: Vec<PathBuf>,
    history_index: usize,
    entries: Vec<FileEntry>,
    selected: HashSet<usize>,
    focused_item: Option<usize>,
    grid_columns: usize,
    scroll_to_idx: Option<usize>,
    pending_navigate: Option<PathBuf>,
    loading: bool,
    error: Option<String>,
    clipboard: Option<Clipboard>,
    progress: Arc<Mutex<Progress>>,
    address_bar: String,
    addr_editing: bool,
    rx: std::sync::mpsc::Receiver<LoadResult>,
    rt: tokio::runtime::Runtime,
    ctx_handle: Option<egui::Context>,
    new_item_dialog: NewItemDialog,
    show_hidden: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_style(&cc.egui_ctx);
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to build tokio runtime");

        let (tx, rx) = std::sync::mpsc::channel();
        let initial_dir = home.clone();
        let show_hidden_init = false;

        rt.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                file_ops::read_dir_entries(&initial_dir, show_hidden_init)
            })
            .await;
            match result {
                Ok(Ok(entries)) => {
                    let _ = tx.send(LoadResult::Done(entries));
                }
                Ok(Err(e)) => {
                    let _ = tx.send(LoadResult::Error(e.to_string()));
                }
                Err(e) => {
                    let _ = tx.send(LoadResult::Error(e.to_string()));
                }
            }
        });

        Self {
            current_dir: home.clone(),
            history: vec![home],
            history_index: 0,
            entries: Vec::new(),
            selected: HashSet::new(),
            focused_item: None,
            grid_columns: 6,
            scroll_to_idx: None,
            pending_navigate: None,
            loading: true,
            error: None,
            clipboard: None,
            progress: Arc::new(Mutex::new(Progress::new())),
            address_bar: String::new(),
            addr_editing: false,
            rx,
            rt,
            ctx_handle: None,
            new_item_dialog: NewItemDialog::new(),
            show_hidden: show_hidden_init,
        }
    }

    fn navigate_to(&mut self, path: PathBuf) {
        if !path.is_dir() {
            self.error = Some(format!("Not a directory: {}", path.display()));
            return;
        }
        self.current_dir = path.clone();
        self.address_bar = path.display().to_string();
        self.selected.clear();
        self.focused_item = None;
        self.history.truncate(self.history_index + 1);
        self.history.push(path.clone());
        self.history_index = self.history.len() - 1;
        self.start_loading(path);
    }

    fn start_loading(&mut self, path: PathBuf) {
        self.loading = true;
        self.error = None;
        self.focused_item = None;
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = rx;
        let ctx = self.ctx_handle.clone();
        let show_hidden = self.show_hidden;
        self.rt.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                file_ops::read_dir_entries(&path, show_hidden)
            })
            .await;
            match result {
                Ok(Ok(entries)) => {
                    let _ = tx.send(LoadResult::Done(entries));
                }
                Ok(Err(e)) => {
                    let _ = tx.send(LoadResult::Error(e.to_string()));
                }
                Err(e) => {
                    let _ = tx.send(LoadResult::Error(e.to_string()));
                }
            }
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
    }

    fn go_back(&mut self) {
        if self.history_index == 0 {
            return;
        }
        self.history_index -= 1;
        let path = self.history[self.history_index].clone();
        self.current_dir = path.clone();
        self.address_bar = path.display().to_string();
        self.selected.clear();
        self.focused_item = None;
        self.start_loading(path);
    }

    fn go_forward(&mut self) {
        if self.history_index + 1 >= self.history.len() {
            return;
        }
        self.history_index += 1;
        let path = self.history[self.history_index].clone();
        self.current_dir = path.clone();
        self.address_bar = path.display().to_string();
        self.selected.clear();
        self.focused_item = None;
        self.start_loading(path);
    }

    fn go_up(&mut self) {
        if let Some(parent) = self.current_dir.parent().map(|p| p.to_path_buf()) {
            if parent != self.current_dir {
                self.navigate_to(parent);
            }
        }
    }

    fn go_home(&mut self) {
        if let Some(home) = dirs::home_dir() {
            self.navigate_to(home);
        }
    }

    fn refresh(&mut self) {
        self.start_loading(self.current_dir.clone());
    }

    fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        self.refresh();
    }

    fn find_terminal() -> Option<String> {
        let candidates = [
            "x-terminal-emulator",
            "gnome-terminal",
            "konsole",
            "xfce4-terminal",
            "mate-terminal",
            "lxterminal",
            "terminator",
            "tilix",
            "alacritty",
            "kitty",
            "foot",
            "xterm",
        ];

        let path_var = std::env::var("PATH").unwrap_or_default();
        for candidate in &candidates {
            for dir in path_var.split(':') {
                let full_path = std::path::Path::new(dir).join(candidate);
                if full_path.exists() {
                    return Some(candidate.to_string());
                }
            }
        }
        None
    }

    fn open_terminal_here(&mut self) {
        let terminal = match Self::find_terminal() {
            Some(t) => t,
            None => {
                self.error = Some("No terminal emulator found in PATH".into());
                return;
            }
        };

        let working_dir = self.current_dir.clone();
        let ctx = self.ctx_handle.clone();

        self.rt.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                std::process::Command::new(&terminal)
                    .current_dir(&working_dir)
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| format!("Failed to launch '{}': {}", terminal, e))
            })
            .await;

            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }

            if let Ok(Err(e)) = result {
                eprintln!("Terminal error: {}", e);
            }
        });
    }

    fn copy_selected(&mut self) {
        let paths: Vec<PathBuf> = self
            .selected
            .iter()
            .filter_map(|&idx| self.entries.get(idx).map(|e| e.path.clone()))
            .collect();
        if paths.is_empty() {
            if let Some(idx) = self.focused_item {
                if let Some(entry) = self.entries.get(idx) {
                    self.clipboard = Some(Clipboard {
                        paths: vec![entry.path.clone()],
                        mode: ClipMode::Copy,
                    });
                    self.error = None;
                }
            }
            return;
        }
        self.clipboard = Some(Clipboard {
            paths,
            mode: ClipMode::Copy,
        });
        self.error = None;
    }

    fn cut_selected(&mut self) {
        let paths: Vec<PathBuf> = self
            .selected
            .iter()
            .filter_map(|&idx| self.entries.get(idx).map(|e| e.path.clone()))
            .collect();
        if paths.is_empty() {
            if let Some(idx) = self.focused_item {
                if let Some(entry) = self.entries.get(idx) {
                    self.clipboard = Some(Clipboard {
                        paths: vec![entry.path.clone()],
                        mode: ClipMode::Cut,
                    });
                    self.error = None;
                }
            }
            return;
        }
        self.clipboard = Some(Clipboard {
            paths,
            mode: ClipMode::Cut,
        });
        self.error = None;
    }

    fn delete_selected(&mut self) {
        let entries: Vec<FileEntry> = self
            .selected
            .iter()
            .filter_map(|&idx| self.entries.get(idx).cloned())
            .collect();

        if entries.is_empty() {
            if let Some(idx) = self.focused_item {
                if let Some(entry) = self.entries.get(idx) {
                    self.delete_entry(entry.clone());
                }
            }
            return;
        }

        for entry in entries {
            self.delete_entry(entry);
        }
    }

    fn delete_entry(&self, entry: FileEntry) {
        let progress = self.progress.clone();
        let ctx = self.ctx_handle.clone();

        {
            let mut p = progress.lock().unwrap();
            *p = Progress::new();
            p.message = format!("Deleting {}...", entry.name);
        }

        self.rt.spawn(async move {
            let result =
                tokio::task::spawn_blocking(move || file_ops::remove_path(&entry.path)).await;
            let mut p = progress.lock().unwrap();
            match result {
                Ok(Ok(())) => {
                    p.message = "Deleted".into();
                    p.finished = true;
                }
                Ok(Err(e)) => {
                    p.error = Some(e.to_string());
                    p.finished = true;
                }
                Err(e) => {
                    p.error = Some(e.to_string());
                    p.finished = true;
                }
            }
            drop(p);
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
    }

    fn copy_by_index(&mut self, idx: usize) {
        if let Some(entry) = self.entries.get(idx) {
            self.clipboard = Some(Clipboard {
                paths: vec![entry.path.clone()],
                mode: ClipMode::Copy,
            });
            self.error = None;
        }
    }

    fn cut_by_index(&mut self, idx: usize) {
        if let Some(entry) = self.entries.get(idx) {
            self.clipboard = Some(Clipboard {
                paths: vec![entry.path.clone()],
                mode: ClipMode::Cut,
            });
            self.error = None;
        }
    }

    fn delete_by_index(&mut self, idx: usize) {
        let entry = match self.entries.get(idx) {
            Some(e) => e.clone(),
            None => return,
        };
        self.delete_entry(entry);
    }

    fn paste(&mut self) {
        let clip = match self.clipboard.take() {
            Some(c) => c,
            None => return,
        };
        let target = self.current_dir.clone();
        let is_cut = clip.mode == ClipMode::Cut;
        let paths = clip.paths.clone();
        let ctx = self.ctx_handle.clone();
        let progress_arc = self.progress.clone();

        {
            let mut p = self.progress.lock().unwrap();
            *p = Progress::new();
            p.message = "Pasting...".into();
        }

        let progress_bg = self.progress.clone();
        self.rt.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                for src in &paths {
                    if let Err(e) = file_ops::copy_path(src, &target, &progress_bg) {
                        return Err(format!("copy {}: {}", src.display(), e));
                    }
                    if is_cut {
                        if let Err(e) = file_ops::remove_path(src) {
                            return Err(format!("remove {}: {}", src.display(), e));
                        }
                    }
                }
                Ok(())
            })
            .await;

            let mut p = progress_arc.lock().unwrap();
            match result {
                Ok(Ok(())) => {
                    p.message = if is_cut { "Cut complete" } else { "Copy complete" }.into();
                    p.finished = true;
                }
                Ok(Err(e)) => {
                    p.error = Some(e);
                    p.finished = true;
                }
                Err(e) => {
                    p.error = Some(e.to_string());
                    p.finished = true;
                }
            }
            drop(p);
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
    }

    fn create_new_item(&mut self) {
        let name = self.new_item_dialog.name.trim().to_string();
        if name.is_empty() {
            self.new_item_dialog.error = Some("Name cannot be empty".into());
            return;
        }
        if name.contains('/') || name.contains('\\') {
            self.new_item_dialog.error = Some("Name cannot contain '/' or '\\'".into());
            return;
        }

        let target_dir = self.current_dir.clone();
        let item_type = self.new_item_dialog.item_type;
        let ctx = self.ctx_handle.clone();

        let final_name = {
            let mut candidate = name.clone();
            let mut counter = 1u32;
            loop {
                let full_path = target_dir.join(&candidate);
                if !full_path.exists() {
                    break candidate;
                }
                let stem = std::path::Path::new(&name)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&name);
                let ext = std::path::Path::new(&name)
                    .extension()
                    .and_then(|s| s.to_str());
                candidate = match ext {
                    Some(e) => format!("{} ({}).{}", stem, counter, e),
                    None => format!("{} ({})", stem, counter),
                };
                counter += 1;
                if counter > 1000 {
                    break candidate;
                }
            }
        };

        let progress = self.progress.clone();
        {
            let mut p = progress.lock().unwrap();
            *p = Progress::new();
            let kind = if item_type == NewItemType::File {
                "file"
            } else {
                "directory"
            };
            p.message = format!("Creating {} '{}'...", kind, final_name);
        }

        self.rt.spawn(async move {
            let full_path = target_dir.join(&final_name);
            let result = tokio::task::spawn_blocking(move || -> Result<(), String> {
                match item_type {
                    NewItemType::File => {
                        std::fs::File::create(&full_path).map_err(|e| e.to_string())?;
                        Ok(())
                    }
                    NewItemType::Directory => {
                        std::fs::create_dir_all(&full_path).map_err(|e| e.to_string())?;
                        Ok(())
                    }
                }
            })
            .await;

            let mut p = progress.lock().unwrap();
            match result {
                Ok(Ok(())) => {
                    p.message = "Created".into();
                    p.finished = true;
                }
                Ok(Err(e)) => {
                    p.error = Some(e);
                    p.finished = true;
                }
                Err(e) => {
                    p.error = Some(e.to_string());
                    p.finished = true;
                }
            }
            drop(p);
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });

        self.new_item_dialog.active = false;
        self.new_item_dialog.name.clear();
        self.new_item_dialog.error = None;
        self.refresh();
    }

    fn poll_results(&mut self) {
        while let Ok(result) = self.rx.try_recv() {
            match result {
                LoadResult::Done(entries) => {
                    self.entries = entries;
                    self.loading = false;
                    self.focused_item = if self.entries.is_empty() {
                        None
                    } else {
                        Some(0)
                    };
                    self.selected.clear();
                    if let Some(idx) = self.focused_item {
                        self.selected.insert(idx);
                    }
                }
                LoadResult::Error(e) => {
                    self.error = Some(e);
                    self.loading = false;
                }
            }
        }
    }

    fn status_text(&self) -> String {
        let folders = self
            .entries
            .iter()
            .filter(|e| e.file_type == FileType::Dir)
            .count();
        let files = self.entries.len() - folders;
        let total_size: u64 = self.entries.iter().map(|e| e.size).sum();
        let free = file_ops::free_space(&self.current_dir)
            .map(|f| format_size(f))
            .unwrap_or_else(|| "?".into());

        let selected_count = self.selected.len();
        let selected_info = if selected_count > 0 {
            format!(" | Selected: {}", selected_count)
        } else {
            String::new()
        };

        let hidden_info = if self.show_hidden {
            String::new()
        } else {
            " | Hidden files are hidden (Ctrl+H to show)".to_string()
        };

        format!(
            "{} folders | {} files: {} | Free: {} | {}{}{}",
            folders,
            files,
            format_size(total_size),
            free,
            self.current_dir.display(),
            selected_info,
            hidden_info
        )
    }
}

// ---------------------------------------------------------------------------
// Стиль
// ---------------------------------------------------------------------------

fn configure_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    ctx.set_style(style);
    let mut visuals = egui::Visuals::dark();
    visuals.window_rounding = egui::Rounding::same(4.0);
    visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(40, 42, 46);
    visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(50, 53, 58);
    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(70, 75, 82);
    visuals.widgets.active.bg_fill = egui::Color32::from_rgb(90, 95, 105);
    visuals.selection.bg_fill = egui::Color32::from_rgb(60, 120, 200);
    ctx.set_visuals(visuals);
}

// ---------------------------------------------------------------------------
// Отрисовка
// ---------------------------------------------------------------------------

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.ctx_handle.is_none() {
            self.ctx_handle = Some(ctx.clone());
        }
        self.poll_results();

        // -------------------------------------------------------------------
        // Обработка клавиатуры
        // -------------------------------------------------------------------
        let is_editing = self.addr_editing || self.new_item_dialog.active;
        if !is_editing && !self.loading {
            let keys = ctx.input(|i| KeyState {
                tab: i.key_pressed(egui::Key::Tab),
                shift: i.modifiers.shift,
                ctrl: i.modifiers.ctrl,
                enter: i.key_pressed(egui::Key::Enter),
                space: i.key_pressed(egui::Key::Space),
                left: i.key_pressed(egui::Key::ArrowLeft),
                right: i.key_pressed(egui::Key::ArrowRight),
                up: i.key_pressed(egui::Key::ArrowUp),
                down: i.key_pressed(egui::Key::ArrowDown),
                delete: i.key_pressed(egui::Key::Delete),
                backspace: i.key_pressed(egui::Key::Backspace),
                ctrl_a: i.modifiers.ctrl && i.key_pressed(egui::Key::A),
                ctrl_h: i.modifiers.ctrl && i.key_pressed(egui::Key::H),
            });

            if keys.ctrl_h {
                self.toggle_hidden();
            }

            if keys.ctrl_a && !self.entries.is_empty() {
                self.selected.clear();
                for idx in 0..self.entries.len() {
                    self.selected.insert(idx);
                }
            }

            if keys.tab && !self.entries.is_empty() {
                let new_idx = match self.focused_item {
                    Some(idx) => {
                        if keys.shift {
                            if idx == 0 {
                                self.entries.len() - 1
                            } else {
                                idx - 1
                            }
                        } else {
                            (idx + 1) % self.entries.len()
                        }
                    }
                    None => 0,
                };
                self.focused_item = Some(new_idx);
                if !keys.ctrl {
                    self.selected.clear();
                    self.selected.insert(new_idx);
                } else {
                    self.selected.insert(new_idx);
                }
                self.scroll_to_idx = Some(new_idx);
            }

            if (keys.left || keys.right || keys.up || keys.down) && !self.entries.is_empty() {
                let cols = self.grid_columns.max(1);
                let current = self.focused_item.unwrap_or(0);
                let new_idx = if keys.left {
                    if current == 0 {
                        current
                    } else {
                        current - 1
                    }
                } else if keys.right {
                    (current + 1).min(self.entries.len().saturating_sub(1))
                } else if keys.up {
                    if current < cols {
                        current
                    } else {
                        current - cols
                    }
                } else {
                    (current + cols).min(self.entries.len().saturating_sub(1))
                };
                self.focused_item = Some(new_idx);
                if !keys.ctrl {
                    self.selected.clear();
                    self.selected.insert(new_idx);
                } else {
                    self.selected.insert(new_idx);
                }
                self.scroll_to_idx = Some(new_idx);
            }

            if keys.enter {
                if let Some(idx) = self.focused_item {
                    if let Some(entry) = self.entries.get(idx) {
                        if entry.file_type == FileType::Dir {
                            self.pending_navigate = Some(entry.path.clone());
                        } else {
                            #[cfg(target_os = "linux")]
                            {
                                let _ = std::process::Command::new("xdg-open")
                                    .arg(&entry.path)
                                    .spawn();
                            }
                        }
                    }
                }
            }

            if keys.space {
                if let Some(idx) = self.focused_item {
                    if self.selected.contains(&idx) {
                        self.selected.remove(&idx);
                    } else {
                        self.selected.insert(idx);
                    }
                }
            }

            if keys.delete {
                self.delete_selected();
            }

            if keys.backspace {
                self.go_up();
            }
        }

        if let Some(path) = self.pending_navigate.take() {
            self.navigate_to(path);
        }

        // -------------------------------------------------------------------
        // Отрисовка панелей
        // -------------------------------------------------------------------

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(self.history_index > 0, |ui| {
                    if ui.button(" < Back ").clicked() {
                        self.go_back();
                    }
                });
                ui.add_enabled_ui(self.history_index + 1 < self.history.len(), |ui| {
                    if ui.button(" Fwd > ").clicked() {
                        self.go_forward();
                    }
                });
                if ui.button(" Up ").clicked() {
                    self.go_up();
                }
                if ui.button(" Home ").clicked() {
                    self.go_home();
                }
                if ui.button(" Refresh ").clicked() {
                    self.refresh();
                }
                ui.separator();

                let hidden_btn_label = if self.show_hidden {
                    "Hide Hidden"
                } else {
                    "Show Hidden"
                };
                if ui.button(hidden_btn_label).clicked() {
                    self.toggle_hidden();
                }

                ui.separator();

                if self.addr_editing {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.address_bar)
                            .desired_width(f32::INFINITY),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.navigate_to(PathBuf::from(self.address_bar.trim()));
                        self.addr_editing = false;
                    }
                    if ui.button("Cancel").clicked() {
                        self.address_bar = self.current_dir.display().to_string();
                        self.addr_editing = false;
                    }
                } else if ui
                    .add(
                        egui::Label::new(self.current_dir.display().to_string())
                            .sense(egui::Sense::click())
                            .selectable(false),
                    )
                    .clicked()
                {
                    self.addr_editing = true;
                    self.address_bar = self.current_dir.display().to_string();
                }
            });
        });

        egui::TopBottomPanel::bottom("statusbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let progress = self.progress.lock().unwrap().clone();
                if !progress.message.is_empty() && !progress.finished {
                    ui.spinner();
                    ui.label(&progress.message);
                    if progress.bytes_total > 0 {
                        ui.label(format!(
                            "{:.1}%",
                            (progress.bytes_done as f64 / progress.bytes_total as f64 * 100.0)
                                .min(100.0)
                        ));
                    }
                } else if let Some(err) = &progress.error {
                    ui.colored_label(egui::Color32::from_rgb(255, 100, 100), err);
                } else {
                    ui.label(self.status_text());
                }
                if let Some(err) = &self.error {
                    ui.separator();
                    ui.colored_label(egui::Color32::from_rgb(255, 100, 100), err);
                }
            });
        });

        egui::SidePanel::left("sidebar")
            .default_width(180.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.heading("Places");
                let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));

                if ui
                    .selectable_label(
                        self.current_dir == home,
                        format!("~ Home ({})", home.display()),
                    )
                    .clicked()
                {
                    self.navigate_to(home.clone());
                }

                for (name, path) in &[
                    ("Desktop", home.join("Desktop")),
                    ("Downloads", home.join("Downloads")),
                    ("Documents", home.join("Documents")),
                ] {
                    if path.exists()
                        && ui
                            .selectable_label(self.current_dir == *path, format!("  {}", name))
                            .clicked()
                    {
                        self.navigate_to(path.clone());
                    }
                }

                ui.add_space(12.0);
                ui.heading("Devices");
                if ui
                    .selectable_label(self.current_dir == PathBuf::from("/"), "/ Filesystem")
                    .clicked()
                {
                    self.navigate_to(PathBuf::from("/"));
                }
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("COPY").clicked() {
                    self.copy_selected();
                }
                if ui.button("CUT").clicked() {
                    self.cut_selected();
                }
                if ui.button("PASTE").clicked() {
                    self.paste();
                }
                if ui.button("DELETE").clicked() {
                    self.delete_selected();
                }
                ui.separator();
                if ui.button("New File").clicked() {
                    self.new_item_dialog.open(NewItemType::File);
                }
                if ui.button("New Dir").clicked() {
                    self.new_item_dialog.open(NewItemType::Directory);
                }
                ui.separator();
                if let Some(clip) = &self.clipboard {
                    ui.label(format!(
                        "Clipboard: {} item(s) [{}]",
                        clip.paths.len(),
                        if clip.mode == ClipMode::Copy {
                            "COPY"
                        } else {
                            "CUT"
                        }
                    ));
                } else {
                    ui.label("Clipboard: empty");
                }
            });
            ui.separator();

            if self.loading {
                ui.vertical_centered(|ui| {
                    ui.add_space(40.0);
                    ui.spinner();
                    ui.label("Loading directory...");
                });
                return;
            }
            if self.entries.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(40.0);
                    ui.label("(empty directory)");
                    ui.label("Right-click here to create a file or directory");
                    if !self.show_hidden {
                        ui.colored_label(
                            egui::Color32::from_rgb(180, 180, 180),
                            "Note: hidden files are hidden. Press Ctrl+H to show them.",
                        );
                    }
                });
                let empty_rect = ui.available_rect_before_wrap();
                let empty_resp = ui.allocate_rect(empty_rect, egui::Sense::click());

                if empty_resp.clicked() {
                    self.selected.clear();
                }

                empty_resp.context_menu(|ui| {
                    if ui.button("Paste").clicked() {
                        self.paste();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("New File...").clicked() {
                        self.new_item_dialog.open(NewItemType::File);
                        ui.close_menu();
                    }
                    if ui.button("New Directory...").clicked() {
                        self.new_item_dialog.open(NewItemType::Directory);
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Open Terminal Here").clicked() {
                        self.open_terminal_here();
                        ui.close_menu();
                    }
                    ui.separator();
                    let hidden_label = if self.show_hidden {
                        "Hide Hidden Files"
                    } else {
                        "Show Hidden Files"
                    };
                    if ui.button(hidden_label).clicked() {
                        self.toggle_hidden();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Refresh").clicked() {
                        self.refresh();
                        ui.close_menu();
                    }
                });
                return;
            }

            // Сетка файлов
            egui::ScrollArea::vertical().show(ui, |ui| {
                let mut path_to_navigate: Option<PathBuf> = None;
                let mut pending_action: Option<ContextMenuAction> = None;

                let avail_width = ui.max_rect().width();
                let item_w = 120.0;
                let item_h = 100.0;
                self.grid_columns = (avail_width / item_w).floor().max(1.0) as usize;

                let ctrl_held = ui.input(|i| i.modifiers.ctrl);

                ui.horizontal_wrapped(|ui| {
                    for (idx, entry) in self.entries.iter().enumerate() {
                        let is_selected = self.selected.contains(&idx);
                        let is_focused = self.focused_item == Some(idx);
                        let resp =
                            file_item_ui(ui, entry, is_selected, is_focused, item_w, item_h);

                        if resp.clicked() {
                            if ctrl_held {
                                if self.selected.contains(&idx) {
                                    self.selected.remove(&idx);
                                } else {
                                    self.selected.insert(idx);
                                }
                            } else {
                                self.selected.clear();
                                self.selected.insert(idx);
                            }
                            self.focused_item = Some(idx);
                        }

                        if resp.double_clicked() {
                            if entry.file_type == FileType::Dir {
                                path_to_navigate = Some(entry.path.clone());
                            } else {
                                #[cfg(target_os = "linux")]
                                {
                                    let _ = std::process::Command::new("xdg-open")
                                        .arg(&entry.path)
                                        .spawn();
                                }
                            }
                        }

                        if is_focused {
                            if self.scroll_to_idx == Some(idx) {
                                resp.scroll_to_me(Some(egui::Align::Center));
                                self.scroll_to_idx = None;
                            }
                        }

                        resp.context_menu(|ui| {
                            ui.label(egui::RichText::new(&entry.name).strong());
                            ui.separator();
                            if ui.button("Copy").clicked() {
                                pending_action = Some(ContextMenuAction::Copy(idx));
                                ui.close_menu();
                            }
                            if ui.button("Cut").clicked() {
                                pending_action = Some(ContextMenuAction::Cut(idx));
                                ui.close_menu();
                            }
                            if ui.button("Delete").clicked() {
                                pending_action = Some(ContextMenuAction::Delete(idx));
                                ui.close_menu();
                            }
                            if entry.file_type == FileType::Dir {
                                ui.separator();
                                if ui.button("Open").clicked() {
                                    pending_action =
                                        Some(ContextMenuAction::Open(entry.path.clone()));
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            if ui.button("Open Terminal Here").clicked() {
                                pending_action = Some(ContextMenuAction::OpenTerminalHere);
                                ui.close_menu();
                            }
                        });
                    }
                });

                if let Some(path) = path_to_navigate {
                    self.navigate_to(path);
                }

                if let Some(action) = pending_action {
                    match action {
                        ContextMenuAction::Copy(idx) => self.copy_by_index(idx),
                        ContextMenuAction::Cut(idx) => self.cut_by_index(idx),
                        ContextMenuAction::Delete(idx) => self.delete_by_index(idx),
                        ContextMenuAction::Open(path) => self.navigate_to(path),
                        ContextMenuAction::OpenTerminalHere => self.open_terminal_here(),
                    }
                }
            });

            // Контекстное меню пустого места
            let remaining_rect = ui.available_rect_before_wrap();
            if remaining_rect.height() > 20.0 {
                let empty_resp = ui.allocate_rect(remaining_rect, egui::Sense::click());

                if empty_resp.clicked() {
                    self.selected.clear();
                }

                empty_resp.context_menu(|ui| {
                    if ui.button("Paste").clicked() {
                        self.paste();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("New File...").clicked() {
                        self.new_item_dialog.open(NewItemType::File);
                        ui.close_menu();
                    }
                    if ui.button("New Directory...").clicked() {
                        self.new_item_dialog.open(NewItemType::Directory);
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Open Terminal Here").clicked() {
                        self.open_terminal_here();
                        ui.close_menu();
                    }
                    ui.separator();
                    let hidden_label = if self.show_hidden {
                        "Hide Hidden Files"
                    } else {
                        "Show Hidden Files"
                    };
                    if ui.button(hidden_label).clicked() {
                        self.toggle_hidden();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Refresh").clicked() {
                        self.refresh();
                        ui.close_menu();
                    }
                });
            }
        });

        // -------------------------------------------------------------------
        // Модальное окно создания (ИСПРАВЛЕНО: Enter теперь работает)
        // -------------------------------------------------------------------
        if self.new_item_dialog.active {
            let title = match self.new_item_dialog.item_type {
                NewItemType::File => "Create New File",
                NewItemType::Directory => "Create New Directory",
            };
            let mut should_create = false;
            let mut should_cancel = false;

            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(format!("Location: {}", self.current_dir.display()));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("Name:");
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.new_item_dialog.name)
                                .desired_width(260.0),
                        );
                        // Автофокус при открытии
                        if !resp.has_focus() {
                            resp.request_focus();
                        }

                        // ИСПРАВЛЕНИЕ: проверяем, что поле В ФОКУСЕ и нажат Enter.
                        // Раньше было `resp.lost_focus()`, что не работало, потому что
                        // при нажатии Enter в активном текстовом поле фокус НЕ теряется.
                        if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            should_create = true;
                        }

                        // Escape работает всегда, независимо от фокуса
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            should_cancel = true;
                        }
                    });
                    if let Some(err) = &self.new_item_dialog.error {
                        ui.colored_label(egui::Color32::from_rgb(255, 100, 100), err);
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Create").clicked() {
                            should_create = true;
                        }
                        if ui.button("Cancel").clicked() {
                            should_cancel = true;
                        }
                    });
                });

            if should_create {
                self.create_new_item();
            }
            if should_cancel {
                self.new_item_dialog.active = false;
                self.new_item_dialog.name.clear();
                self.new_item_dialog.error = None;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Отрисовка элемента
// ---------------------------------------------------------------------------

fn file_item_ui(
    ui: &mut egui::Ui,
    entry: &FileEntry,
    selected: bool,
    focused: bool,
    width: f32,
    height: f32,
) -> egui::Response {
    let size = egui::vec2(width, height);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());

    if ui.is_rect_visible(rect) {
        let bg = if selected {
            ui.visuals().selection.bg_fill
        } else if response.hovered() {
            ui.visuals().widgets.hovered.bg_fill
        } else {
            egui::Color32::TRANSPARENT
        };
        ui.painter()
            .rect_filled(rect, egui::Rounding::same(6.0), bg);

        if focused {
            ui.painter().rect_stroke(
                rect,
                egui::Rounding::same(6.0),
                egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 200, 50)),
            );
        }

        let icon_size = egui::vec2(48.0, 40.0);
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.min.y + 28.0),
            icon_size,
        );
        ui.painter().rect_filled(
            icon_rect,
            egui::Rounding::same(6.0),
            entry.file_type.color(),
        );
        ui.painter().text(
            icon_rect.center(),
            egui::Align2::CENTER_CENTER,
            entry.file_type.label(),
            egui::FontId::proportional(12.0),
            egui::Color32::WHITE,
        );

        let name_rect = egui::Rect::from_min_max(
            egui::pos2(rect.min.x + 4.0, icon_rect.max.y + 4.0),
            egui::pos2(rect.max.x - 4.0, rect.max.y - 2.0),
        );
        let text_color = if selected {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().text_color()
        };
        ui.painter().text(
            name_rect.center(),
            egui::Align2::CENTER_CENTER,
            truncate_name(&entry.name, 15),
            egui::FontId::proportional(12.0),
            text_color,
        );
    }
    response
}

// ---------------------------------------------------------------------------
// Точка входа
// ---------------------------------------------------------------------------

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([700.0, 450.0])
            .with_title("Catalog"),
        ..Default::default()
    };
    eframe::run_native(
        "Catalog",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

mod files;

#[cfg(target_os = "android")]
mod platform;

#[cfg(not(target_os = "android"))]
mod platform {
    pub fn has_all_files_access() -> bool {
        true
    }
    pub fn request_all_files_access() {}
    pub fn open_file(_path: &str, _mime: &str) {}
    pub fn insets_dp() -> (f32, f32) {
        (0.0, 0.0)
    }
    pub fn back_request_seq() -> i64 {
        0
    }
    pub fn finish_activity() {}
}

use files::{Entry, SortMode};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

slint::include_modules!();

struct State {
    current: PathBuf,
    sort: SortMode,
    selected: Option<PathBuf>,
    clipboard: Option<(PathBuf, bool)>,
    search_query: String,
    search_due: Option<Instant>,
    search_rx: Option<Receiver<SearchMsg>>,
    toast_deadline: Option<Instant>,
    last_back_seq: i64,
    generation: Arc<AtomicU64>,
    pending_jobs: usize,
    job_tx: Sender<JobResult>,
    job_rx: Receiver<JobResult>,
    search_timer: Timer,
    job_timer: Timer,
    toast_timer: Timer,
    permission_timer: Timer,
}

enum SearchMsg {
    Batch { generation: u64, items: Vec<Entry> },
    Done { generation: u64 },
}

struct JobResult {
    result: Result<(), String>,
    success: String,
}

enum Job {
    Delete(PathBuf),
    Copy(PathBuf, PathBuf),
    Move(PathBuf, PathBuf),
}

fn ui_entry(entry: &Entry, subtitle: String) -> FileEntry {
    FileEntry {
        name: entry.name.clone().into(),
        path: entry.path.to_string_lossy().to_string().into(),
        subtitle: subtitle.into(),
        is_dir: entry.is_dir,
        kind: entry.kind,
    }
}

fn empty_files() -> ModelRc<FileEntry> {
    ModelRc::new(VecModel::from(Vec::<FileEntry>::new()))
}

fn toast(ui: &AppWindow, state: &Rc<RefCell<State>>, message: &str) {
    ui.set_toast_text(message.into());
    ui.set_toast_visible(true);
    state.borrow_mut().toast_deadline = Some(Instant::now() + Duration::from_millis(2800));
}

fn refresh(ui: &AppWindow, state: &Rc<RefCell<State>>) {
    let (current, sort) = {
        let s = state.borrow();
        (s.current.clone(), s.sort)
    };
    match files::list_dir(&current, sort) {
        Ok(entries) => {
            let items: Vec<FileEntry> = entries
                .iter()
                .map(|entry| ui_entry(entry, files::entry_subtitle(entry)))
                .collect();
            let count = items.len();
            ui.set_files(ModelRc::new(VecModel::from(items)));
            ui.set_path(current.to_string_lossy().to_string().into());
            ui.set_can_go_up(!files::is_storage_root(&current) && current.parent().is_some());
            ui.set_count_text(
                if count == 1 {
                    "1 Eintrag".to_string()
                } else {
                    format!("{} Einträge", count)
                }
                .into(),
            );
        }
        Err(err) => {
            ui.set_files(empty_files());
            ui.set_count_text("0 Einträge".into());
            toast(ui, state, &format!("Ordner nicht lesbar: {}", err));
        }
    }
}

fn navigate(ui: &AppWindow, state: &Rc<RefCell<State>>, target: PathBuf) {
    if target.is_dir() {
        state.borrow_mut().current = target;
        refresh(ui, state);
    } else {
        toast(ui, state, "Ordner nicht gefunden");
    }
}

fn selected(state: &Rc<RefCell<State>>) -> Option<PathBuf> {
    state.borrow().selected.clone()
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\0')
}

fn close_search(ui: &AppWindow, state: &Rc<RefCell<State>>) {
    {
        let mut s = state.borrow_mut();
        s.generation.fetch_add(1, Ordering::SeqCst);
        s.search_rx = None;
        s.search_due = None;
        s.search_query.clear();
    }
    ui.set_search_mode(false);
    ui.set_search_query("".into());
    ui.set_searching(false);
    ui.set_search_results(empty_files());
}

fn handle_back(ui: &AppWindow, state: &Rc<RefCell<State>>) {
    if ui.get_dialog_kind() != 0 {
        ui.set_dialog_kind(0);
        return;
    }
    if ui.get_search_mode() {
        close_search(ui, state);
        return;
    }
    let current = state.borrow().current.clone();
    if files::is_storage_root(&current) || current == Path::new("/") {
        platform::finish_activity();
    } else if let Some(parent) = current.parent() {
        navigate(ui, state, parent.to_path_buf());
    }
}

fn start_search(ui: &AppWindow, state: &Rc<RefCell<State>>) {
    let (root, query, generation_counter, generation) = {
        let s = state.borrow();
        let generation = s.generation.fetch_add(1, Ordering::SeqCst) + 1;
        (
            s.current.clone(),
            s.search_query.trim().to_string(),
            s.generation.clone(),
            generation,
        )
    };

    if query.is_empty() {
        state.borrow_mut().search_rx = None;
        ui.set_searching(false);
        ui.set_search_results(empty_files());
        return;
    }

    let (tx, rx) = channel::<SearchMsg>();
    state.borrow_mut().search_rx = Some(rx);
    ui.set_searching(true);
    ui.set_search_results(empty_files());

    std::thread::spawn(move || {
        let tx_batch = tx.clone();
        files::search_blocking(
            &root,
            &query,
            400,
            generation,
            &generation_counter,
            |batch| {
                let _ = tx_batch.send(SearchMsg::Batch {
                    generation,
                    items: batch,
                });
            },
        );
        let _ = tx.send(SearchMsg::Done { generation });
    });
}

fn poll_search(ui: &AppWindow, state: &Rc<RefCell<State>>) {
    let mut messages = Vec::new();
    let mut disconnected = false;
    if let Some(rx) = state.borrow().search_rx.as_ref() {
        loop {
            match rx.try_recv() {
                Ok(message) => messages.push(message),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
    }

    let current_generation = state.borrow().generation.load(Ordering::SeqCst);
    let mut finished = disconnected;

    for message in messages {
        match message {
            SearchMsg::Batch { generation, items } if generation == current_generation => {
                let ui_items: Vec<FileEntry> = items
                    .iter()
                    .map(|entry| ui_entry(entry, entry.path.to_string_lossy().to_string()))
                    .collect();
                ui.set_search_results(ModelRc::new(VecModel::from(ui_items)));
            }
            SearchMsg::Done { generation } if generation == current_generation => {
                finished = true;
            }
            _ => {}
        }
    }

    if finished {
        state.borrow_mut().search_rx = None;
        ui.set_searching(false);
    }
}

fn run_job(ui: &AppWindow, state: &Rc<RefCell<State>>, job: Job, success: String) {
    let tx = {
        let mut s = state.borrow_mut();
        s.pending_jobs += 1;
        s.job_tx.clone()
    };
    ui.set_busy(true);

    std::thread::spawn(move || {
        let result = match &job {
            Job::Delete(path) => files::delete_path(path),
            Job::Copy(src, dst) => files::copy_recursive(src, dst),
            Job::Move(src, dst) => files::move_path(src, dst),
        };
        let _ = tx.send(JobResult {
            result: result.map_err(|err| err.to_string()),
            success,
        });
    });
}

fn poll_jobs(ui: &AppWindow, state: &Rc<RefCell<State>>) {
    let mut results = Vec::new();
    {
        let s = state.borrow();
        while let Ok(result) = s.job_rx.try_recv() {
            results.push(result);
        }
    }

    for result in results {
        {
            let mut s = state.borrow_mut();
            s.pending_jobs = s.pending_jobs.saturating_sub(1);
        }
        match result.result {
            Ok(()) => {
                refresh(ui, state);
                if ui.get_search_mode() {
                    start_search(ui, state);
                }
                toast(ui, state, &result.success);
            }
            Err(err) => toast(ui, state, &format!("Fehler: {}", err)),
        }
    }

    if state.borrow().pending_jobs == 0 {
        ui.set_busy(false);
    }
}

fn show_roots_dialog(ui: &AppWindow) {
    let roots = files::storage_roots();
    let items: Vec<RootEntry> = roots
        .iter()
        .map(|(name, path)| {
            let subtitle = files::free_space(path)
                .map(|free| format!("{} frei", files::format_size(free)))
                .unwrap_or_else(|| path.to_string_lossy().to_string());
            RootEntry {
                name: name.clone().into(),
                path: path.to_string_lossy().to_string().into(),
                subtitle: subtitle.into(),
            }
        })
        .collect();
    ui.set_roots(ModelRc::new(VecModel::from(items)));
    ui.set_dialog_title("Speicherorte".into());
    ui.set_dialog_kind(7);
}

fn set_clipboard(ui: &AppWindow, state: &Rc<RefCell<State>>, cut: bool) {
    let Some(path) = selected(state) else {
        return;
    };
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());
    state.borrow_mut().clipboard = Some((path, cut));
    ui.set_clipboard_active(true);
    ui.set_clipboard_label(
        format!(
            "{}: {}",
            if cut { "Ausgeschnitten" } else { "Kopiert" },
            name
        )
        .into(),
    );
    ui.set_dialog_kind(0);
    toast(ui, state, "Zielordner öffnen und „Einfügen“ wählen");
}

fn paste(ui: &AppWindow, state: &Rc<RefCell<State>>) {
    let Some((src, cut)) = state.borrow_mut().clipboard.take() else {
        return;
    };
    let current = state.borrow().current.clone();
    let Some(name) = src.file_name().map(|name| name.to_string_lossy().to_string()) else {
        return;
    };

    if cut && src.parent() == Some(current.as_path()) {
        state.borrow_mut().clipboard = Some((src, cut));
        toast(ui, state, "Bereits im Zielordner");
        return;
    }

    let dst = files::unique_destination(&current, &name);
    if dst.starts_with(&src) {
        state.borrow_mut().clipboard = Some((src, cut));
        toast(ui, state, "Ziel liegt im Quellordner");
        return;
    }

    ui.set_clipboard_active(false);
    let job = if cut {
        Job::Move(src, dst)
    } else {
        Job::Copy(src, dst)
    };
    run_job(
        ui,
        state,
        job,
        if cut {
            "Verschoben".to_string()
        } else {
            "Kopiert".to_string()
        },
    );
}

fn setup(ui: &AppWindow) {
    let granted = platform::has_all_files_access();
    ui.set_has_permission(granted);
    ui.set_sort_label("Name".into());
    ui.set_sort_mode(0);
    ui.set_path("Rustle".into());
    let (safe_top, safe_bottom) = platform::insets_dp();
    ui.set_safe_top(safe_top);
    ui.set_safe_bottom(safe_bottom);

    let roots = files::storage_roots();
    let start = roots
        .first()
        .map(|(_, path)| path.clone())
        .unwrap_or_else(|| PathBuf::from("/"));

    let (job_tx, job_rx) = channel();
    let last_back_seq = platform::back_request_seq();

    let state = Rc::new(RefCell::new(State {
        current: start,
        sort: SortMode::Name,
        selected: None,
        clipboard: None,
        search_query: String::new(),
        search_due: None,
        search_rx: None,
        toast_deadline: None,
        last_back_seq,
        generation: Arc::new(AtomicU64::new(0)),
        pending_jobs: 0,
        job_tx,
        job_rx,
        search_timer: Timer::default(),
        job_timer: Timer::default(),
        toast_timer: Timer::default(),
        permission_timer: Timer::default(),
    }));

    // Berechtigung nach Rückkehr aus den Systemeinstellungen automatisch erkennen.
    {
        let weak_ui = ui.as_weak();
        let weak_state = Rc::downgrade(&state);
        state.borrow().permission_timer.start(
            TimerMode::Repeated,
            Duration::from_millis(800),
            move || {
                let (Some(ui), Some(state)) = (weak_ui.upgrade(), weak_state.upgrade()) else {
                    return;
                };
                let (top, bottom) = platform::insets_dp();
                if (ui.get_safe_top() - top).abs() > 0.5 {
                    ui.set_safe_top(top);
                }
                if (ui.get_safe_bottom() - bottom).abs() > 0.5 {
                    ui.set_safe_bottom(bottom);
                }
                if !ui.get_has_permission() && platform::has_all_files_access() {
                    ui.set_has_permission(true);
                    refresh(&ui, &state);
                }
            },
        );
    }

    // Suche: Entprellen und Trefferbündel abholen.
    {
        let weak_ui = ui.as_weak();
        let weak_state = Rc::downgrade(&state);
        state.borrow().search_timer.start(
            TimerMode::Repeated,
            Duration::from_millis(100),
            move || {
                let (Some(ui), Some(state)) = (weak_ui.upgrade(), weak_state.upgrade()) else {
                    return;
                };
                let due = state.borrow().search_due;
                if let Some(due) = due {
                    if Instant::now() >= due {
                        state.borrow_mut().search_due = None;
                        start_search(&ui, &state);
                    }
                }
                poll_search(&ui, &state);
            },
        );
    }

    // Hintergrund-Jobs abholen.
    {
        let weak_ui = ui.as_weak();
        let weak_state = Rc::downgrade(&state);
        state.borrow().job_timer.start(
            TimerMode::Repeated,
            Duration::from_millis(150),
            move || {
                let (Some(ui), Some(state)) = (weak_ui.upgrade(), weak_state.upgrade()) else {
                    return;
                };
                let seq = platform::back_request_seq();
                let changed = {
                    let mut s = state.borrow_mut();
                    if s.last_back_seq != seq {
                        s.last_back_seq = seq;
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    handle_back(&ui, &state);
                }
                poll_jobs(&ui, &state);
            },
        );
    }

    // Toast ausblenden.
    {
        let weak_ui = ui.as_weak();
        let weak_state = Rc::downgrade(&state);
        state.borrow().toast_timer.start(
            TimerMode::Repeated,
            Duration::from_millis(250),
            move || {
                let (Some(ui), Some(state)) = (weak_ui.upgrade(), weak_state.upgrade()) else {
                    return;
                };
                let deadline = state.borrow().toast_deadline;
                if let Some(deadline) = deadline {
                    if Instant::now() >= deadline {
                        state.borrow_mut().toast_deadline = None;
                        ui.set_toast_visible(false);
                    }
                }
            },
        );
    }

    ui.on_open_entry({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move |path| {
            let Some(ui) = weak_ui.upgrade() else { return };
            let path = PathBuf::from(path.to_string());
            if path.is_dir() {
                navigate(&ui, &state, path);
            } else {
                platform::open_file(&path.to_string_lossy(), files::mime_for(&path));
            }
        }
    });

    ui.on_show_actions({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move |path| {
            let Some(ui) = weak_ui.upgrade() else { return };
            let path = PathBuf::from(path.to_string());
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| path.to_string_lossy().to_string());
            state.borrow_mut().selected = Some(path);
            ui.set_dialog_title(name.into());
            ui.set_dialog_kind(1);
        }
    });

    ui.on_go_up({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak_ui.upgrade() else { return };
            let current = state.borrow().current.clone();
            if files::is_storage_root(&current) || current == Path::new("/") {
                toast(&ui, &state, "Oberste Ebene erreicht");
            } else if let Some(parent) = current.parent() {
                navigate(&ui, &state, parent.to_path_buf());
            }
        }
    });

    ui.on_open_roots({
        let weak_ui = ui.as_weak();
        move || {
            if let Some(ui) = weak_ui.upgrade() {
                show_roots_dialog(&ui);
            }
        }
    });

    ui.on_open_root({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move |path| {
            let Some(ui) = weak_ui.upgrade() else { return };
            ui.set_dialog_kind(0);
            navigate(&ui, &state, PathBuf::from(path.to_string()));
        }
    });

    ui.on_request_permission(platform::request_all_files_access);

    ui.on_recheck_permission({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak_ui.upgrade() else { return };
            if platform::has_all_files_access() {
                ui.set_has_permission(true);
                refresh(&ui, &state);
            } else {
                toast(&ui, &state, "Zugriff noch nicht erteilt");
            }
        }
    });

    ui.on_show_menu({
        let weak_ui = ui.as_weak();
        move || {
            if let Some(ui) = weak_ui.upgrade() {
                ui.set_dialog_title("Menü".into());
                ui.set_dialog_kind(8);
            }
        }
    });

    ui.on_show_sort({
        let weak_ui = ui.as_weak();
        move || {
            if let Some(ui) = weak_ui.upgrade() {
                ui.set_dialog_title("Sortieren".into());
                ui.set_dialog_kind(6);
            }
        }
    });

    ui.on_new_folder({
        let weak_ui = ui.as_weak();
        move || {
            if let Some(ui) = weak_ui.upgrade() {
                ui.set_dialog_title("Neuer Ordner".into());
                ui.set_dialog_input("".into());
                ui.set_dialog_primary("Anlegen".into());
                ui.set_dialog_kind(4);
            }
        }
    });

    ui.on_set_sort({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move |mode| {
            let Some(ui) = weak_ui.upgrade() else { return };
            let (sort, label) = match mode {
                1 => (SortMode::Size, "Größe"),
                2 => (SortMode::Date, "Datum"),
                _ => (SortMode::Name, "Name"),
            };
            state.borrow_mut().sort = sort;
            ui.set_sort_mode(mode);
            ui.set_sort_label(label.into());
            ui.set_dialog_kind(0);
            refresh(&ui, &state);
        }
    });

    ui.on_toggle_search({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak_ui.upgrade() else { return };
            if ui.get_search_mode() {
                close_search(&ui, &state);
            } else {
                ui.set_search_mode(true);
                ui.set_search_query("".into());
                ui.set_search_results(empty_files());
                ui.set_searching(false);
            }
        }
    });

    ui.on_search_changed({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move |text| {
            let Some(ui) = weak_ui.upgrade() else { return };
            let mut s = state.borrow_mut();
            s.search_query = text.to_string();
            s.search_due = Some(Instant::now() + Duration::from_millis(320));
            drop(s);
            ui.set_searching(true);
        }
    });

    ui.on_search_close({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move || {
            if let Some(ui) = weak_ui.upgrade() {
                close_search(&ui, &state);
            }
        }
    });

    ui.on_open_result({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move |path| {
            let Some(ui) = weak_ui.upgrade() else { return };
            let path = PathBuf::from(path.to_string());
            if path.is_dir() {
                close_search(&ui, &state);
                navigate(&ui, &state, path);
            } else {
                platform::open_file(&path.to_string_lossy(), files::mime_for(&path));
            }
        }
    });

    ui.on_action_open({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak_ui.upgrade() else { return };
            let Some(path) = selected(&state) else { return };
            ui.set_dialog_kind(0);
            if path.is_dir() {
                navigate(&ui, &state, path);
            } else {
                platform::open_file(&path.to_string_lossy(), files::mime_for(&path));
            }
        }
    });

    ui.on_action_rename({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak_ui.upgrade() else { return };
            let Some(path) = selected(&state) else { return };
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            ui.set_dialog_title("Umbenennen".into());
            ui.set_dialog_input(name.into());
            ui.set_dialog_primary("Speichern".into());
            ui.set_dialog_kind(2);
        }
    });

    ui.on_action_copy({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move || {
            if let Some(ui) = weak_ui.upgrade() {
                set_clipboard(&ui, &state, false);
            }
        }
    });

    ui.on_action_cut({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move || {
            if let Some(ui) = weak_ui.upgrade() {
                set_clipboard(&ui, &state, true);
            }
        }
    });

    ui.on_action_delete({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak_ui.upgrade() else { return };
            let Some(path) = selected(&state) else { return };
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| path.to_string_lossy().to_string());
            ui.set_dialog_title("Löschen".into());
            ui.set_dialog_info(format!("„{}“ endgültig löschen?", name).into());
            ui.set_dialog_primary("Löschen".into());
            ui.set_dialog_kind(3);
        }
    });

    ui.on_action_details({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak_ui.upgrade() else { return };
            let Some(path) = selected(&state) else { return };
            let meta = fs::metadata(&path).ok();
            let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            let size = if is_dir {
                "—".to_string()
            } else {
                meta.as_ref()
                    .map(|m| files::format_size(m.len()))
                    .unwrap_or_else(|| "—".into())
            };
            let modified = meta
                .and_then(|m| m.modified().ok())
                .map(files::format_time)
                .unwrap_or_else(|| "—".into());
            let info = format!(
                "{}\n\nTyp: {}\nGröße: {}\nGeändert: {}",
                path.display(),
                if is_dir { "Ordner" } else { "Datei" },
                size,
                modified
            );
            ui.set_dialog_title("Details".into());
            ui.set_dialog_info(info.into());
            ui.set_dialog_kind(5);
        }
    });

    ui.on_paste_here({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move || {
            if let Some(ui) = weak_ui.upgrade() {
                paste(&ui, &state);
            }
        }
    });

    ui.on_clear_clipboard({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak_ui.upgrade() else { return };
            state.borrow_mut().clipboard = None;
            ui.set_clipboard_active(false);
            ui.set_clipboard_label("".into());
        }
    });

    ui.on_dialog_cancel({
        let weak_ui = ui.as_weak();
        move || {
            if let Some(ui) = weak_ui.upgrade() {
                ui.set_dialog_kind(0);
            }
        }
    });

    ui.on_dialog_confirm({
        let weak_ui = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak_ui.upgrade() else { return };
            match ui.get_dialog_kind() {
                2 => {
                    let Some(src) = selected(&state) else { return };
                    let name = ui.get_dialog_input().to_string().trim().to_string();
                    if !valid_name(&name) {
                        toast(&ui, &state, "Ungültiger Name");
                        return;
                    }
                    let Some(parent) = src.parent() else { return };
                    let dst = parent.join(&name);
                    if dst == src {
                        ui.set_dialog_kind(0);
                        return;
                    }
                    if dst.exists() {
                        toast(&ui, &state, "Name existiert bereits");
                        return;
                    }
                    match fs::rename(&src, &dst) {
                        Ok(()) => {
                            ui.set_dialog_kind(0);
                            refresh(&ui, &state);
                            if ui.get_search_mode() {
                                start_search(&ui, &state);
                            }
                            toast(&ui, &state, "Umbenannt");
                        }
                        Err(err) => toast(&ui, &state, &format!("Fehler: {}", err)),
                    }
                }
                3 => {
                    let Some(path) = selected(&state) else { return };
                    ui.set_dialog_kind(0);
                    run_job(&ui, &state, Job::Delete(path), "Gelöscht".to_string());
                }
                4 => {
                    let name = ui.get_dialog_input().to_string().trim().to_string();
                    if !valid_name(&name) {
                        toast(&ui, &state, "Ungültiger Name");
                        return;
                    }
                    let current = state.borrow().current.clone();
                    let dst = current.join(&name);
                    if dst.exists() {
                        toast(&ui, &state, "Existiert bereits");
                        return;
                    }
                    match fs::create_dir(&dst) {
                        Ok(()) => {
                            ui.set_dialog_kind(0);
                            refresh(&ui, &state);
                            if ui.get_search_mode() {
                                start_search(&ui, &state);
                            }
                            toast(&ui, &state, "Ordner angelegt");
                        }
                        Err(err) => toast(&ui, &state, &format!("Fehler: {}", err)),
                    }
                }
                _ => {
                    ui.set_dialog_kind(0);
                }
            }
        }
    });

    if granted {
        refresh(ui, &state);
    }
}

/// Vorkompiliertes Skia (skia-bindings) referenziert `std::__ndk1::__hash_memory`,
/// das in der libc++ von NDK r29 fehlt (UnsatisfiedLinkError beim Laden). Die
/// Funktion wird nur für prozessinterne Hash-Tabellen genutzt, daher genügt ein
/// konsistenter Hash (FNV-1a).
///
/// # Safety
/// `ptr` muss auf `len` lesbare Bytes zeigen; ein Null-Zeiger ist nur mit `len == 0` gültig.
#[no_mangle]
pub unsafe extern "C" fn _ZNSt6__ndk113__hash_memoryEPKvm(ptr: *const u8, len: usize) -> usize {
    let mut hash: u64 = 0xcbf29ce484222325;
    if !ptr.is_null() {
        let bytes = std::slice::from_raw_parts(ptr, len);
        for byte in bytes {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    hash as usize
}

#[cfg(target_os = "android")]
#[allow(improper_ctypes_definitions)]
#[no_mangle]
pub extern "C" fn android_main(app: slint::android::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("Rustle"),
    );
    log::info!("Rustle startet");

    if let Err(err) = slint::android::init(app) {
        log::error!(
            "Slint-Android-Backend konnte nicht initialisiert werden: {:?}",
            err
        );
        return;
    }

    let ui = match AppWindow::new() {
        Ok(ui) => ui,
        Err(err) => {
            log::error!("Fenster konnte nicht erstellt werden: {:?}", err);
            return;
        }
    };

    setup(&ui);

    if let Err(err) = ui.run() {
        log::error!("UI-Loop beendet: {:?}", err);
    }
}

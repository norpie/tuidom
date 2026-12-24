use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, batch, effect, state, view};

use super::*;
use crate::async_trait;
use crate::theme::{FocusMark, RowHighlight, Shape, Theme, install_theme};

/// A folder of its own under the system's temporary folder, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    /// `base/project` holding a folder with a file, an empty folder, two files and a hidden one.
    fn new() -> Scratch {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "tuidom-file-picker-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let project = base.join("project");
        fs::create_dir_all(project.join("src")).unwrap();
        fs::create_dir_all(project.join("empty")).unwrap();
        fs::write(project.join("src/main.rs"), "").unwrap();
        fs::write(project.join("b.txt"), "").unwrap();
        fs::write(project.join("C.txt"), "").unwrap();
        fs::write(project.join(".hidden"), "").unwrap();
        Scratch(base)
    }

    fn project(&self) -> PathBuf {
        self.0.join("project")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Fixture {
    h: Harness,
    picked: Signal<Vec<PathBuf>>,
}

/// A picker on `root`, focused, on a screen it fits.
fn fixture(root: &Path, mode: PickMode) -> Fixture {
    let picked = state(Vec::new());
    let root = root.to_path_buf();
    let mut h = Harness::new(30, 8, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(30));
        style.height(Length::Cells(8));
        view! {
            FilePicker {
                root: root.clone(),
                on_pick: move |path: PathBuf| picked.update(|p| p.push(path)),
                mode: mode,
                style: style.clone(),
            }
        }
    });
    let tree = tree(&mut h);
    h.focus(tree);
    Fixture { h, picked }
}

/// A picker on `root` given the app's `selected` signal.
fn bound(root: &Path, selected: Signal<Option<PathBuf>>) -> Harness {
    let root = root.to_path_buf();
    let mut h = Harness::new(30, 8, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(30));
        style.height(Length::Cells(8));
        view! {
            FilePicker {
                root: root.clone(),
                on_pick: |_: PathBuf| {},
                selected: Some(selected),
                style: style.clone(),
            }
        }
    });
    let tree = tree(&mut h);
    h.focus(tree);
    h
}

#[test]
fn a_path_the_app_writes_opens_the_folders_above_it_and_is_selected() {
    let scratch = Scratch::new();
    let main = scratch.project().join("src/main.rs");
    let selected = state(None::<PathBuf>);
    let mut h = bound(&scratch.project(), selected);
    assert_eq!(selected.get(), Some(scratch.project().join("empty")));

    selected.set(Some(main.clone()));
    assert_eq!(
        rows(&mut h),
        ["▸ empty/", "▾ src/", "    main.rs", "  b.txt", "  C.txt"]
    );
    assert!(main.to_string_lossy().starts_with(h.row(0).trim_end()));
    assert_eq!(selected.get(), Some(main));
    assert!(!filled_at(&mut h, 1, 0));
    assert!(filled_at(&mut h, 2, 0));
}

#[test]
fn the_selected_signal_follows_the_keys() {
    let scratch = Scratch::new();
    let selected = state(None::<PathBuf>);
    let mut h = bound(&scratch.project(), selected);
    h.press(KeyCode::Down);
    assert_eq!(selected.get(), Some(scratch.project().join("src")));
}

#[test]
fn a_path_outside_the_root_written_later_moves_the_selection_to_the_first_row() {
    let scratch = Scratch::new();
    let selected = state(None::<PathBuf>);
    let mut h = bound(&scratch.project(), selected);
    h.press(KeyCode::Down);
    selected.set(Some(scratch.0.clone()));
    h.screen();
    assert_eq!(selected.get(), Some(scratch.project().join("empty")));
}

/// The tree's focusable frame, the picker's second child.
fn tree(h: &mut Harness) -> NodeId {
    let doc = h.document();
    let picker = doc.node(doc.root()).unwrap().children[0];
    doc.node(picker).unwrap().children[1]
}

/// Rows of the tree, below the path line, read from one settled screen so a listing arriving
/// from another thread cannot land between two of them.
fn rows(h: &mut Harness) -> Vec<String> {
    h.screen()
        .lines()
        .skip(1)
        .filter(|row| !row.is_empty())
        .map(str::to_string)
        .collect()
}

#[test]
fn folders_come_first_then_files_by_name_without_hidden_ones() {
    let scratch = Scratch::new();
    let mut f = fixture(&scratch.project(), PickMode::File);
    assert_eq!(rows(&mut f.h), ["▸ empty/", "▸ src/", "  b.txt", "  C.txt"]);
}

#[test]
fn the_path_line_shows_the_selected_path() {
    let scratch = Scratch::new();
    let mut f = fixture(&scratch.project(), PickMode::File);
    f.h.press(KeyCode::Down);
    let shown = f.h.row(0);
    let src = scratch.project().join("src").to_string_lossy().into_owned();
    assert!(
        src.starts_with(&shown),
        "{shown:?} is not the start of {src:?}"
    );
    assert_eq!(
        f.h.cell(0, 0).unwrap().fg,
        Some(crate::test_support::shown(
            &Theme::dark(),
            "--muted-foreground"
        ))
    );
}

#[test]
fn enter_on_a_file_picks_it() {
    let scratch = Scratch::new();
    let mut f = fixture(&scratch.project(), PickMode::File);
    f.h.press(KeyCode::End);
    f.h.press(KeyCode::Enter);
    assert_eq!(f.picked.get(), vec![scratch.project().join("C.txt")]);
}

#[test]
fn enter_on_a_folder_opens_it_and_an_empty_one_turns_into_a_leaf() {
    let scratch = Scratch::new();
    let mut f = fixture(&scratch.project(), PickMode::File);
    f.h.press(KeyCode::Down);
    f.h.press(KeyCode::Enter);
    assert_eq!(
        rows(&mut f.h),
        ["▸ empty/", "▾ src/", "    main.rs", "  b.txt", "  C.txt"]
    );

    f.h.press(KeyCode::Up);
    f.h.press(KeyCode::Right);
    assert_eq!(rows(&mut f.h)[0], "  empty/");
    assert!(f.picked.get().is_empty());
}

#[test]
fn dot_shows_and_hides_hidden_names() {
    let scratch = Scratch::new();
    let mut f = fixture(&scratch.project(), PickMode::File);
    f.h.press(KeyCode::Char('.'));
    assert_eq!(
        rows(&mut f.h),
        ["▸ empty/", "▸ src/", "  .hidden", "  b.txt", "  C.txt"]
    );
    f.h.press(KeyCode::Char('.'));
    assert_eq!(rows(&mut f.h).len(), 4);
}

#[test]
fn hiding_the_selected_name_moves_the_selection_to_the_first_row() {
    let scratch = Scratch::new();
    let mut f = fixture(&scratch.project(), PickMode::File);
    f.h.press(KeyCode::Char('.'));
    f.h.press(KeyCode::Down);
    f.h.press(KeyCode::Down);
    assert_eq!(rows(&mut f.h)[2], "  .hidden");
    assert!(filled_at(&mut f.h, 2, 0));

    f.h.press(KeyCode::Char('.'));
    assert!(filled_at(&mut f.h, 0, 1));
}

#[test]
fn backspace_moves_up_with_the_folder_left_open_and_selected() {
    let scratch = Scratch::new();
    let mut f = fixture(&scratch.project(), PickMode::File);
    f.h.press(KeyCode::Backspace);
    assert_eq!(
        rows(&mut f.h),
        [
            "▾ project/",
            "  ▸ empty/",
            "  ▸ src/",
            "    b.txt",
            "    C.txt"
        ]
    );

    f.h.press(KeyCode::Enter);
    assert_eq!(rows(&mut f.h), ["▸ project/"]);
}

#[test]
fn backspace_with_keep_root_leaves_the_root_and_passes_the_key_on() {
    let scratch = Scratch::new();
    let root = scratch.project();
    let backspaces = state(0);
    let mut h = Harness::new(30, 8, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(30));
        style.height(Length::Cells(8));
        view! {
            box {
                on_key_press: move |ev| {
                    if ev.code == KeyCode::Backspace {
                        backspaces.update(|n| *n += 1);
                    }
                },
                FilePicker {
                    root: root.clone(),
                    on_pick: |_: PathBuf| {},
                    keep_root: true,
                    style: style.clone(),
                }
            }
        }
    });
    let doc = h.document();
    let outer = doc.node(doc.root()).unwrap().children[0];
    let picker = doc.node(outer).unwrap().children[0];
    let tree = doc.node(picker).unwrap().children[1];
    h.focus(tree);
    let (before, path) = (rows(&mut h), h.row(0));

    h.press(KeyCode::Backspace);
    assert_eq!(rows(&mut h), before);
    assert_eq!(h.row(0), path);
    assert_eq!(backspaces.get(), 1);
}

#[test]
fn a_folder_picker_leaves_files_out_and_picks_with_enter() {
    let scratch = Scratch::new();
    let mut f = fixture(&scratch.project(), PickMode::Folder);
    assert_eq!(rows(&mut f.h), ["▸ empty/", "▸ src/"]);

    f.h.press(KeyCode::Down);
    f.h.press(KeyCode::Enter);
    assert_eq!(f.picked.get(), vec![scratch.project().join("src")]);
    assert_eq!(rows(&mut f.h)[1], "▸ src/");
}

#[test]
fn a_folder_that_cannot_be_read_says_why() {
    let scratch = Scratch::new();
    let mut f = fixture(&scratch.project().join("missing"), PickMode::File);
    assert_eq!(rows(&mut f.h), ["  (not found)"]);
    f.h.press(KeyCode::Enter);
    assert!(f.picked.get().is_empty());
    assert!(!filled_at(&mut f.h, 0, 1), "before");
    f.h.press(KeyCode::Home);
    assert!(!filled_at(&mut f.h, 0, 1));
}

/// A source over made-up folders that lists one only once `released` is set, as a source on
/// another machine answers later. Dropping a listing still waiting sets `dropped`.
struct Remote {
    folders: HashMap<PathBuf, Result<Vec<FileEntry>, String>>,
    released: Arc<AtomicBool>,
    dropped: Arc<AtomicBool>,
}

struct Waiting(Arc<AtomicBool>);

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[async_trait]
impl FileSource for Remote {
    async fn list(&self, folder: &Path) -> Result<Vec<FileEntry>, String> {
        let waiting = Waiting(self.dropped.clone());
        while !self.released.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        std::mem::forget(waiting);
        self.folders
            .get(folder)
            .cloned()
            .unwrap_or_else(|| Err("not found".to_string()))
    }
}

fn entry(path: &str, dir: bool) -> FileEntry {
    let path = PathBuf::from(path);
    FileEntry::new(
        path.file_name().unwrap().to_string_lossy().into_owned(),
        path,
        dir,
    )
}

/// A picker on `/srv` of a remote with a folder and two files, and the flags it was given.
fn remote() -> (Harness, Arc<AtomicBool>, Arc<AtomicBool>) {
    let released = Arc::new(AtomicBool::new(false));
    let dropped = Arc::new(AtomicBool::new(false));
    let source: Arc<dyn FileSource> = Arc::new(Remote {
        folders: HashMap::from([
            (
                PathBuf::from("/srv"),
                Ok(vec![
                    entry("/srv/notes.md", false),
                    entry("/srv/app", true),
                    entry("/srv/Cargo.toml", false),
                ]),
            ),
            (
                PathBuf::from("/srv/app"),
                Err("permission denied".to_string()),
            ),
        ]),
        released: released.clone(),
        dropped: dropped.clone(),
    });
    let mut h = Harness::new(30, 8, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(30));
        style.height(Length::Cells(8));
        view! {
            FilePicker {
                root: PathBuf::from("/srv"),
                on_pick: |_: PathBuf| {},
                source: source.clone(),
                style: style.clone(),
            }
        }
    });
    let tree = tree(&mut h);
    h.focus(tree);
    (h, released, dropped)
}

/// Let the listing tasks run until `done` holds of the rows, for at most a second.
async fn settle(h: &mut Harness, done: impl Fn(&[String]) -> bool) -> Vec<String> {
    for _ in 0..1000 {
        let shown = rows(h);
        if done(&shown) {
            return shown;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    rows(h)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_from_a_source_that_answers_later_shows_loading_until_it_arrives() {
    let (mut h, released, _) = remote();
    assert_eq!(rows(&mut h), ["  loading…"]);

    released.store(true, Ordering::SeqCst);
    let shown = settle(&mut h, |rows| rows.len() == 3).await;
    assert_eq!(shown, ["▸ app/", "  Cargo.toml", "  notes.md"]);

    h.press(KeyCode::Right);
    let shown = settle(&mut h, |rows| rows.iter().any(|row| row.contains("denied"))).await;
    assert_eq!(shown[0], "  app/  (permission denied)");
    assert_eq!(h.row(0).trim_end(), "/srv/app");

    h.press(KeyCode::Down);
    assert_eq!(h.row(0).trim_end(), "/srv/Cargo.toml");
    h.press(KeyCode::Up);
    h.press(KeyCode::Right);
    h.press(KeyCode::Down);
    assert_eq!(h.row(0).trim_end(), "/srv/Cargo.toml");
}

#[test]
fn an_entrys_detail_is_drawn_muted_after_its_name() {
    let source: Arc<dyn FileSource> = Arc::new(Remote {
        folders: HashMap::from([(
            PathBuf::from("/srv"),
            Ok(vec![
                entry("/srv/a.txt", false),
                entry("/srv/b.txt", false).detail("2 KB"),
            ]),
        )]),
        released: Arc::new(AtomicBool::new(true)),
        dropped: Arc::new(AtomicBool::new(false)),
    });
    let mut h = Harness::new(30, 8, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(30));
        style.height(Length::Cells(8));
        view! {
            FilePicker {
                root: PathBuf::from("/srv"),
                on_pick: |_: PathBuf| {},
                source: source.clone(),
                style: style.clone(),
            }
        }
    });
    let (x, y) = h.find_text("b.txt").unwrap();
    assert_eq!(h.row(y).trim_end(), "  b.txt  2 KB");
    let name = h.cell(x, y).unwrap();
    let detail = h.cell(x + 7, y).unwrap();
    assert_eq!(detail.text, "2");
    assert_ne!(name.fg, detail.fg);
}

/// Whether tree row `y` has the selected row's fill, told apart from row `plain`, which has the
/// plain one.
fn filled_at(h: &mut Harness, y: i32, plain: i32) -> bool {
    h.cell(10, y + 1).unwrap().bg != h.cell(10, plain + 1).unwrap().bg
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_row_is_selected_once_a_listing_replaces_loading() {
    let (mut h, released, _) = remote();
    released.store(true, Ordering::SeqCst);
    settle(&mut h, |rows| rows.len() == 3).await;
    assert_eq!(h.row(0).trim_end(), "/srv/app");
    assert!(filled_at(&mut h, 0, 1));

    h.press(KeyCode::Down);
    assert_eq!(h.row(0).trim_end(), "/srv/Cargo.toml");
    assert!(filled_at(&mut h, 1, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn unmounting_the_picker_drops_a_listing_still_waiting() {
    let (h, _, dropped) = remote();
    drop(h);
    for _ in 0..1000 {
        if dropped.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(dropped.load(Ordering::SeqCst));
}

/// The dark theme with the plain row fill and ring focus these tests were written against.
fn filled() -> Theme {
    Theme {
        shape: Shape {
            focus: FocusMark::Ring,
            row: RowHighlight::Fill,
            ..Shape::default()
        },
        ..Theme::dark()
    }
}

/// A picker on `root` given a refresh handle.
fn refreshable(root: &Path, handle: FilePickerRef) -> Harness {
    let root = root.to_path_buf();
    let mut h = Harness::new(30, 8, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(30));
        style.height(Length::Cells(8));
        view! {
            FilePicker {
                root: root.clone(),
                on_pick: |_: PathBuf| {},
                picker_ref: Some(handle),
                style: style.clone(),
            }
        }
    });
    let tree = tree(&mut h);
    h.focus(tree);
    h
}

#[test]
fn refreshing_a_folder_lists_what_was_added_and_keeps_the_selection() {
    let scratch = Scratch::new();
    let handle = file_picker_ref();
    let mut h = refreshable(&scratch.project(), handle);
    h.press(KeyCode::Down);
    h.press(KeyCode::Right);
    h.press(KeyCode::Down);
    assert_eq!(rows(&mut h)[..3], ["▸ empty/", "▾ src/", "    main.rs"]);
    assert!(filled_at(&mut h, 2, 0));

    let src = scratch.project().join("src");
    fs::write(src.join("lib.rs"), "").unwrap();
    assert_eq!(rows(&mut h)[2], "    main.rs");
    handle.refresh(&src);
    assert_eq!(
        rows(&mut h)[..4],
        ["▸ empty/", "▾ src/", "    lib.rs", "    main.rs"]
    );
    assert!(filled_at(&mut h, 3, 0));
}

#[test]
fn refreshing_a_folder_that_failed_lists_it_once_it_exists() {
    let scratch = Scratch::new();
    let missing = scratch.project().join("missing");
    let handle = file_picker_ref();
    let mut h = refreshable(&missing, handle);
    assert_eq!(rows(&mut h), ["  (not found)"]);

    fs::create_dir_all(&missing).unwrap();
    fs::write(missing.join("a.txt"), "").unwrap();
    handle.refresh(&missing);
    assert_eq!(rows(&mut h), ["  a.txt"]);
    assert!(filled_at(&mut h, 0, 1));
}

#[test]
fn an_effect_that_refreshes_folders_runs_only_for_what_it_reads() {
    static RUNS: AtomicUsize = AtomicUsize::new(0);
    let scratch = Scratch::new();
    let handle = file_picker_ref();
    let mut h = refreshable(&scratch.project(), handle);
    h.press(KeyCode::Down);
    h.press(KeyCode::Right);
    assert_eq!(rows(&mut h)[..3], ["▸ empty/", "▾ src/", "    main.rs"]);

    let changed = state(0);
    let project = scratch.project();
    effect(move || {
        changed.get();
        // Stops an effect that reruns itself from running up to the flush limit.
        if RUNS.fetch_add(1, Ordering::SeqCst) >= 10 {
            return;
        }
        handle.refresh(&project);
        handle.refresh(&project.join("src"));
    });
    h.screen();
    assert_eq!(RUNS.load(Ordering::SeqCst), 1);

    changed.set(1);
    h.screen();
    assert_eq!(RUNS.load(Ordering::SeqCst), 2);
}

#[test]
fn refreshing_with_no_picker_or_an_unread_folder_does_nothing() {
    let scratch = Scratch::new();
    file_picker_ref().refresh(&scratch.project());
    let handle = file_picker_ref();
    let mut h = refreshable(&scratch.project(), handle);
    let before = rows(&mut h);
    handle.refresh(&scratch.project().join("src"));
    assert_eq!(rows(&mut h), before);
}

type Folders = Arc<Mutex<HashMap<PathBuf, Vec<FileEntry>>>>;

/// A source over made-up folders that a test changes between listings. A listing waits until
/// `released` is set and then has what the folder holds at that moment.
struct Changeable {
    folders: Folders,
    released: Arc<AtomicBool>,
    listed: Arc<AtomicUsize>,
}

#[async_trait]
impl FileSource for Changeable {
    async fn list(&self, folder: &Path) -> Result<Vec<FileEntry>, String> {
        while !self.released.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let folders = self.folders.lock().unwrap();
        self.listed.fetch_add(1, Ordering::SeqCst);
        folders
            .get(folder)
            .cloned()
            .ok_or_else(|| "not found".to_string())
    }
}

struct Changing {
    h: Harness,
    handle: FilePickerRef,
    selected: Signal<Option<PathBuf>>,
    folders: Folders,
    released: Arc<AtomicBool>,
    /// How many listings the source has returned.
    listed: Arc<AtomicUsize>,
}

impl Changing {
    fn add(&self, folder: &str, path: &str, dir: bool) {
        let mut folders = self.folders.lock().unwrap();
        folders
            .get_mut(Path::new(folder))
            .unwrap()
            .push(entry(path, dir));
    }

    /// Holds listings back, then asks for `folder` again and writes `wanted` as the selection.
    fn refresh_and_select(&mut self, folder: &str, wanted: &str) {
        self.released.store(false, Ordering::SeqCst);
        self.handle.refresh(Path::new(folder));
        self.selected.set(Some(PathBuf::from(wanted)));
        self.h.screen();
    }

    async fn release(&mut self, done: impl Fn(&[String]) -> bool) -> Vec<String> {
        self.released.store(true, Ordering::SeqCst);
        settle(&mut self.h, done).await
    }
}

/// A listed picker on `/srv`, holding a folder `sub` with one file, and two files.
async fn changing() -> Changing {
    changing_given(None).await
}

async fn changing_given(expanded: Option<Signal<HashSet<PathBuf>>>) -> Changing {
    let folders: Folders = Arc::new(Mutex::new(HashMap::from([
        (
            PathBuf::from("/srv"),
            vec![
                entry("/srv/sub", true),
                entry("/srv/a.txt", false),
                entry("/srv/b.txt", false),
            ],
        ),
        (
            PathBuf::from("/srv/sub"),
            vec![entry("/srv/sub/x.rs", false)],
        ),
    ])));
    let released = Arc::new(AtomicBool::new(true));
    let listed = Arc::new(AtomicUsize::new(0));
    let source: Arc<dyn FileSource> = Arc::new(Changeable {
        folders: folders.clone(),
        released: released.clone(),
        listed: listed.clone(),
    });
    let handle = file_picker_ref();
    let selected = state(None::<PathBuf>);
    let mut h = Harness::new(30, 8, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(30));
        style.height(Length::Cells(8));
        view! {
            FilePicker {
                root: PathBuf::from("/srv"),
                on_pick: |_: PathBuf| {},
                picker_ref: Some(handle),
                selected: Some(selected),
                expanded: expanded,
                source: source.clone(),
                style: style.clone(),
            }
        }
    });
    let tree = tree(&mut h);
    h.focus(tree);
    let shown = settle(&mut h, |rows| rows.len() == 3).await;
    assert_eq!(shown, ["▸ sub/", "  a.txt", "  b.txt"]);
    Changing {
        h,
        handle,
        selected,
        folders,
        released,
        listed,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_path_written_while_a_refresh_reads_its_folder_is_selected_once_listed() {
    let mut f = changing().await;
    f.add("/srv", "/srv/new.txt", false);
    f.refresh_and_select("/srv", "/srv/new.txt");
    assert_eq!(f.selected.get(), Some(PathBuf::from("/srv/new.txt")));
    assert_eq!(rows(&mut f.h), ["▸ sub/", "  a.txt", "  b.txt"]);

    let shown = f.release(|rows| rows.len() == 4).await;
    assert_eq!(shown, ["▸ sub/", "  a.txt", "  b.txt", "  new.txt"]);
    assert_eq!(f.selected.get(), Some(PathBuf::from("/srv/new.txt")));
    assert!(filled_at(&mut f.h, 3, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_path_a_refresh_does_not_list_gives_way_to_the_first_row_once_listed() {
    let mut f = changing().await;
    f.add("/srv", "/srv/lib", true);
    f.refresh_and_select("/srv", "/srv/gone.txt");
    assert_eq!(f.selected.get(), Some(PathBuf::from("/srv/gone.txt")));

    f.release(|rows| rows.len() == 4).await;
    assert_eq!(f.selected.get(), Some(PathBuf::from("/srv/lib")));
    assert!(filled_at(&mut f.h, 0, 2));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_path_written_while_an_open_folder_is_read_again_is_selected_once_listed() {
    let mut f = changing().await;
    f.h.press(KeyCode::Right);
    settle(&mut f.h, |rows| rows.len() == 4).await;
    f.add("/srv/sub", "/srv/sub/new.rs", false);
    f.refresh_and_select("/srv/sub", "/srv/sub/new.rs");
    assert_eq!(f.selected.get(), Some(PathBuf::from("/srv/sub/new.rs")));
    assert_eq!(rows(&mut f.h), ["▾ sub/", "    x.rs", "  a.txt", "  b.txt"]);

    let shown = f.release(|rows| rows.len() == 5).await;
    assert_eq!(
        shown,
        ["▾ sub/", "    new.rs", "    x.rs", "  a.txt", "  b.txt"]
    );
    assert_eq!(f.selected.get(), Some(PathBuf::from("/srv/sub/new.rs")));
    assert!(filled_at(&mut f.h, 1, 2));
}

/// The local disk, noting each folder it is asked for.
struct Logged(Arc<Mutex<Vec<PathBuf>>>);

#[async_trait]
impl FileSource for Logged {
    async fn list(&self, folder: &Path) -> Result<Vec<FileEntry>, String> {
        self.0.lock().unwrap().push(folder.to_path_buf());
        LocalFiles.list(folder).await
    }
}

struct Opening {
    h: Harness,
    root: Signal<PathBuf>,
    expanded: Signal<HashSet<PathBuf>>,
    selected: Signal<Option<PathBuf>>,
    asked: Arc<Mutex<Vec<PathBuf>>>,
}

/// A focused picker on `root` bound to `open` and to a selection.
fn opening(root: &Path, open: &[PathBuf]) -> Opening {
    let root = state(root.to_path_buf());
    let expanded = state(open.iter().cloned().collect::<HashSet<_>>());
    let selected = state(None::<PathBuf>);
    let asked = Arc::new(Mutex::new(Vec::new()));
    let source: Arc<dyn FileSource> = Arc::new(Logged(asked.clone()));
    let mut h = Harness::new(30, 9, move || {
        install_theme(filled());
        let mut style = Style::new();
        style.width(Length::Cells(30));
        style.height(Length::Cells(9));
        view! {
            FilePicker {
                root: root.get(),
                on_pick: |_: PathBuf| {},
                selected: Some(selected),
                expanded: Some(expanded),
                source: source.clone(),
                style: style.clone(),
            }
        }
    });
    let tree = tree(&mut h);
    h.focus(tree);
    Opening {
        h,
        root,
        expanded,
        selected,
        asked,
    }
}

const CLOSED: [&str; 4] = ["▸ empty/", "▸ src/", "  b.txt", "  C.txt"];
const SRC_OPEN: [&str; 5] = ["▸ empty/", "▾ src/", "    main.rs", "  b.txt", "  C.txt"];

#[test]
fn folders_opened_and_closed_by_hand_show_in_the_signal() {
    let scratch = Scratch::new();
    let src = scratch.project().join("src");
    let mut f = opening(&scratch.project(), &[]);
    f.h.press(KeyCode::Down);
    for (opens, closes) in [
        (KeyCode::Right, KeyCode::Left),
        (KeyCode::Enter, KeyCode::Enter),
    ] {
        f.h.press(opens);
        assert_eq!(f.expanded.get(), HashSet::from([src.clone()]));
        assert_eq!(rows(&mut f.h), SRC_OPEN);
        f.h.press(closes);
        assert_eq!(f.expanded.get(), HashSet::new());
        assert_eq!(rows(&mut f.h), CLOSED);
    }
}

#[test]
fn what_the_signal_holds_at_mount_starts_open() {
    let scratch = Scratch::new();
    let src = scratch.project().join("src");
    let mut f = opening(&scratch.project(), std::slice::from_ref(&src));
    assert_eq!(rows(&mut f.h), SRC_OPEN);
    assert_eq!(f.expanded.get(), HashSet::from([src]));
}

#[test]
fn a_folder_the_app_adds_is_read_and_shown_and_one_it_removes_closes() {
    let scratch = Scratch::new();
    let src = scratch.project().join("src");
    let mut f = opening(&scratch.project(), &[]);
    assert_eq!(*f.asked.lock().unwrap(), [scratch.project()]);

    f.expanded.set(HashSet::from([src.clone()]));
    assert_eq!(rows(&mut f.h), SRC_OPEN);
    assert_eq!(*f.asked.lock().unwrap(), [scratch.project(), src.clone()]);

    f.expanded.set(HashSet::new());
    assert_eq!(rows(&mut f.h), CLOSED);
    assert_eq!(f.expanded.get(), HashSet::new());
}

#[test]
fn a_nested_folder_is_read_without_the_ones_above_it_opening() {
    let scratch = Scratch::new();
    let deep = scratch.project().join("src/deep");
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("x.rs"), "").unwrap();
    let mut f = opening(&scratch.project(), &[]);

    f.expanded.set(HashSet::from([deep.clone()]));
    assert_eq!(rows(&mut f.h), CLOSED);
    assert_eq!(*f.asked.lock().unwrap(), [scratch.project(), deep.clone()]);
    assert_eq!(f.expanded.get(), HashSet::from([deep]));

    f.h.press(KeyCode::Down);
    f.h.press(KeyCode::Right);
    assert_eq!(rows(&mut f.h)[1..4], ["▾ src/", "  ▾ deep/", "      x.rs"]);
}

#[test]
fn the_open_folders_are_kept_across_root_changes_and_read_only_under_the_root() {
    let scratch = Scratch::new();
    let project = scratch.project();
    let (src, empty) = (project.join("src"), project.join("empty"));
    let mut f = opening(&project, std::slice::from_ref(&src));

    f.h.press(KeyCode::Backspace);
    assert_eq!(
        f.expanded.get(),
        HashSet::from([src.clone(), project.clone()])
    );
    assert_eq!(
        rows(&mut f.h)[..4],
        ["▾ project/", "  ▸ empty/", "  ▾ src/", "      main.rs"]
    );

    f.asked.lock().unwrap().clear();
    f.root.set(empty.clone());
    assert_eq!(rows(&mut f.h), Vec::<String>::new());
    assert_eq!(
        f.expanded.get(),
        HashSet::from([src.clone(), project.clone()])
    );
    // A folder added while the root does not cover it waits until it does.
    let other = scratch.0.join("other");
    fs::create_dir_all(&other).unwrap();
    f.expanded.update(|open| {
        open.insert(other.clone());
    });
    f.h.screen();
    assert_eq!(*f.asked.lock().unwrap(), [empty]);

    f.root.set(project);
    // `empty` has been read by now, so it is a leaf.
    assert_eq!(rows(&mut f.h)[..3], ["  empty/", "▾ src/", "    main.rs"]);
    assert!(!f.asked.lock().unwrap().contains(&other));
    f.root.set(scratch.0.clone());
    let shown = rows(&mut f.h);
    assert_eq!(shown[..3], ["▾ project/", "    empty/", "  ▾ src/"]);
    assert!(f.asked.lock().unwrap().contains(&other));
}

#[test]
fn a_path_the_app_selects_adds_the_folders_above_it_to_the_signal() {
    let scratch = Scratch::new();
    let src = scratch.project().join("src");
    let main = src.join("main.rs");
    let mut f = opening(&scratch.project(), &[]);
    f.selected.set(Some(main.clone()));
    assert_eq!(rows(&mut f.h), SRC_OPEN);
    assert_eq!(f.expanded.get(), HashSet::from([src]));
    assert_eq!(f.selected.get(), Some(main));
}

#[test]
fn a_batch_writing_the_open_folders_with_the_selection_and_root_applies_them_all() {
    let scratch = Scratch::new();
    let project = scratch.project();
    let deep = project.join("src/deep");
    fs::create_dir_all(&deep).unwrap();
    let x = deep.join("x.rs");
    fs::write(&x, "").unwrap();
    let (src, empty) = (project.join("src"), project.join("empty"));
    let all = HashSet::from([src.clone(), deep.clone(), empty.clone()]);

    for order in 0..6 {
        // From another root, so that the root changes too.
        let mut f = opening(&empty, std::slice::from_ref(&src));
        let writes: [&dyn Fn(); 3] = [
            &|| f.root.set(project.clone()),
            &|| f.expanded.set(HashSet::from([empty.clone()])),
            &|| f.selected.set(Some(x.clone())),
        ];
        let [a, b, c] = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ][order];
        batch(|| {
            writes[a]();
            writes[b]();
            writes[c]();
        });
        let shown = rows(&mut f.h);
        assert_eq!(
            shown[..4],
            // `empty` was the root, so it is known to be a leaf.
            ["  empty/", "▾ src/", "  ▾ deep/", "      x.rs"][..],
            "order {order}: {shown:?}"
        );
        assert_eq!(f.expanded.get(), all, "order {order}");
        assert_eq!(f.selected.get(), Some(x.clone()), "order {order}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_the_app_adds_shows_its_children_once_they_arrive() {
    let mut f = changing_with_expanded().await;
    let expanded = f.expanded;
    f.f.released.store(false, Ordering::SeqCst);
    expanded.set(HashSet::from([PathBuf::from("/srv/sub")]));
    assert_eq!(rows(&mut f.f.h), ["▾ sub/  loading…", "  a.txt", "  b.txt"]);
    let shown =
        f.f.release(|rows| rows.iter().any(|row| row.contains("x.rs")))
            .await;
    assert_eq!(shown, ["▾ sub/", "    x.rs", "  a.txt", "  b.txt"]);
    assert_eq!(expanded.get(), HashSet::from([PathBuf::from("/srv/sub")]));
}

#[cfg(unix)]
#[test]
fn an_open_folder_whose_path_is_not_utf8_is_left_as_it_is() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let odd = PathBuf::from(OsStr::from_bytes(b"/srv/o\xff"));
    let mut inside = odd.clone();
    inside.push("in.txt");
    let source: Arc<dyn FileSource> = Arc::new(Remote {
        folders: HashMap::from([
            (
                PathBuf::from("/srv"),
                Ok(vec![FileEntry::new("odd", odd.clone(), true)]),
            ),
            (
                odd.clone(),
                Ok(vec![FileEntry::new("in.txt", inside, false)]),
            ),
        ]),
        released: Arc::new(AtomicBool::new(true)),
        dropped: Arc::new(AtomicBool::new(false)),
    });
    for at_mount in [true, false] {
        let initial = if at_mount {
            HashSet::from([odd.clone()])
        } else {
            HashSet::new()
        };
        let expanded = state(initial);
        let source = source.clone();
        let mut h = Harness::new(30, 8, move || {
            install_theme(filled());
            view! {
                FilePicker {
                    root: PathBuf::from("/srv"),
                    on_pick: |_: PathBuf| {},
                    expanded: Some(expanded),
                    source: source.clone(),
                }
            }
        });
        if !at_mount {
            let tree = tree(&mut h);
            h.focus(tree);
            h.press(KeyCode::Right);
        }
        assert_eq!(rows(&mut h), ["▾ odd/", "    in.txt"], "{at_mount}");
        assert_eq!(expanded.get(), HashSet::from([odd.clone()]), "{at_mount}");
    }
}

struct ChangingExpanded {
    f: Changing,
    expanded: Signal<HashSet<PathBuf>>,
}

/// [`changing`], bound to a set of open folders.
async fn changing_with_expanded() -> ChangingExpanded {
    let expanded = state(HashSet::new());
    ChangingExpanded {
        f: changing_given(Some(expanded)).await,
        expanded,
    }
}

/// The listing arrives on a Tokio thread while this one keeps the selecting effect running, so a
/// picker that stored it in more than one write moves the selection in some round.
#[tokio::test(flavor = "multi_thread")]
async fn a_selection_holds_while_effects_run_as_its_listing_arrives() {
    let mut f = changing().await;
    f.h.press(KeyCode::Right);
    settle(&mut f.h, |rows| rows.len() == 4).await;
    for round in 0..100 {
        // Two new files, so that writing one and then the other keeps rerunning the effect.
        let paths = ["a", "b"].map(|name| format!("/srv/sub/{name}{round}.rs"));
        f.folders.lock().unwrap().insert(
            PathBuf::from("/srv/sub"),
            paths.iter().map(|path| entry(path, false)).collect(),
        );
        f.released.store(false, Ordering::SeqCst);
        f.handle.refresh(Path::new("/srv/sub"));
        let listed = f.listed.load(Ordering::SeqCst);
        let mut returned = None;
        for wanted in paths.iter().map(PathBuf::from).cycle() {
            f.selected.set(Some(wanted.clone()));
            f.h.runtime().pump();
            assert_eq!(f.selected.get(), Some(wanted), "round {round}");
            f.released.store(true, Ordering::SeqCst);
            if returned.is_none() && f.listed.load(Ordering::SeqCst) != listed {
                returned = Some(Instant::now());
            }
            // Long enough for the listing to have been stored after the source returned it.
            if returned.is_some_and(|at| at.elapsed() > Duration::from_micros(500)) {
                break;
            }
        }
    }
    let shown = rows(&mut f.h);
    assert_eq!(shown[1..3], ["    a99.rs", "    b99.rs"]);
}

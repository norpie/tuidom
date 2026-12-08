use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;

use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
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
    let picker = doc.get_node(doc.root()).unwrap().children[0];
    doc.get_node(picker).unwrap().children[1]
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
    let outer = doc.get_node(doc.root()).unwrap().children[0];
    let picker = doc.get_node(outer).unwrap().children[0];
    let tree = doc.get_node(picker).unwrap().children[1];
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
    assert_eq!(h.row(y as u16).trim_end(), "  b.txt  2 KB");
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
                handle: Some(handle),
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
fn refreshing_with_no_picker_or_an_unread_folder_does_nothing() {
    let scratch = Scratch::new();
    file_picker_ref().refresh(&scratch.project());
    let handle = file_picker_ref();
    let mut h = refreshable(&scratch.project(), handle);
    let before = rows(&mut h);
    handle.refresh(&scratch.project().join("src"));
    assert_eq!(rows(&mut h), before);
}

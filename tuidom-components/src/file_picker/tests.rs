use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use tuidom::NodeId;
use tuidom::event::KeyCode;
use tuidom::style::{Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, state, view};

use super::*;
use crate::theme::{Theme, install_theme};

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
        install_theme(Theme::dark());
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

/// The tree's focusable frame, the picker's second child.
fn tree(h: &mut Harness) -> NodeId {
    let doc = h.document();
    let picker = doc.get_node(doc.root()).unwrap().children[0];
    doc.get_node(picker).unwrap().children[1]
}

/// Rows of the tree, below the path line.
fn rows(h: &mut Harness) -> Vec<String> {
    (1..8)
        .map(|y| h.row(y))
        .filter(|row| !row.is_empty())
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
}

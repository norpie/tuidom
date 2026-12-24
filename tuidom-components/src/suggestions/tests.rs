use tuidom::event::{KeyCode, KeyModifiers};
use tuidom::style::{FlexDirection, Length, Style};
use tuidom_ui::testing::Harness;
use tuidom_ui::{Signal, node_ref, state, view};

use super::*;
use crate::theme::{Theme, install_theme};

fn items() -> Vec<MenuItem> {
    vec![
        MenuItem::new("Open file"),
        MenuItem::new("Close tab"),
        MenuItem::new("Copy path"),
        MenuItem {
            disabled: true,
            ..MenuItem::new("Compile")
        },
    ]
}

struct Fixture {
    h: Harness,
    query: Signal<String>,
    open: Signal<bool>,
    chosen: Signal<Vec<usize>>,
    dismissed: Signal<u32>,
}

/// A field whose value is the query, with suggestions under it, focused.
fn fixture() -> Fixture {
    keyed_fixture(None)
}

/// The same, with `keys` as the list's prop.
fn keyed_fixture(keys: Option<SuggestionKeys>) -> Fixture {
    bound_fixture(keys, None)
}

/// The same, with `highlight` bound as well.
fn bound_fixture(
    keys: Option<SuggestionKeys>,
    highlight: Option<Signal<Option<usize>>>,
) -> Fixture {
    let (query, open, chosen, dismissed) = (
        state(String::new()),
        state(true),
        state(Vec::new()),
        state(0),
    );
    let mut h = Harness::new(30, 12, move || {
        install_theme(Theme::dark());
        let field = node_ref();
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        let mut wide = Style::new();
        wide.width(Length::Cells(20));
        wide.height(Length::Cells(1));
        view! {
            box {
                style: column.clone(),
                input { ref: field, "test_id": "field", bind_value: query, style: wide.clone() },
                text("below"),
                box { "test_id": "after", focusable: true, text("after") },
                Suggestions {
                    items: items(),
                    query: query.get(),
                    open: open.get(),
                    anchor: field,
                    input: field,
                    on_select: move |i| chosen.update(|c| c.push(i)),
                    on_dismiss: move |()| dismissed.update(|n| *n += 1),
                    keys: keys.clone(),
                    highlight: highlight,
                },
            }
        }
    });
    let field = h.find_attr("test_id", "field").unwrap();
    h.focus(field);
    Fixture {
        h,
        query,
        open,
        chosen,
        dismissed,
    }
}

fn field(f: &mut Fixture) -> Option<tuidom::NodeId> {
    f.h.find_attr("test_id", "field")
}

#[test]
fn typing_narrows_the_list_while_the_input_keeps_focus() {
    let mut f = fixture();
    assert!(f.h.find_text("Open file").is_some());
    f.h.type_text("co");
    assert_eq!(f.query.get(), "co");
    assert!(f.h.find_text("Open file").is_none());
    let copy = f.h.find_text("Copy path").unwrap();
    let close = f.h.find_text("Close tab").unwrap();
    assert!(copy.1 < close.1, "the prefix match ranks first");
    assert_eq!(f.h.document().focused(), field(&mut f));
}

#[test]
fn up_down_and_enter_in_the_input_pick_a_match() {
    let mut f = fixture();
    f.h.press(KeyCode::Down);
    f.h.press(KeyCode::Down);
    f.h.press(KeyCode::Up);
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![1]);

    // The highlight goes back to the first match when the query changes.
    f.h.type_text("c");
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![1, 1]);
    assert_eq!(f.h.document().focused(), field(&mut f));
}

#[test]
fn a_disabled_item_is_skipped_and_nothing_matched_leaves_enter_alone() {
    let mut f = fixture();
    for _ in 0..5 {
        f.h.press(KeyCode::Down);
    }
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![2]);

    f.h.type_text("zz");
    assert!(f.h.find_text("No matches").is_some());
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![2]);
}

#[test]
fn escape_calls_on_dismiss_and_a_closed_list_takes_no_keys() {
    let mut f = fixture();
    f.h.press(KeyCode::Esc);
    assert_eq!(f.dismissed.get(), 1);

    f.open.set(false);
    assert!(f.h.find_text("Open file").is_none());
    f.h.press(KeyCode::Enter);
    f.h.press(KeyCode::Esc);
    assert_eq!(f.chosen.get(), Vec::<usize>::new());
    assert_eq!(f.dismissed.get(), 1);
}

#[test]
fn the_pointer_highlights_a_row_without_taking_focus_and_a_click_picks() {
    let mut f = fixture();
    let (x, y) = f.h.find_text("Copy path").unwrap();
    f.h.hover(x, y);
    assert_eq!(f.h.document().focused(), field(&mut f));
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![2]);

    f.h.click_text("Close tab");
    assert_eq!(f.chosen.get(), vec![2, 1]);
    assert_eq!(f.h.document().focused(), field(&mut f));
}

fn tab_chooses() -> SuggestionKeys {
    SuggestionKeys {
        choose: vec![(KeyCode::Tab, KeyModifiers::empty())],
        ..SuggestionKeys::default()
    }
}

#[test]
fn a_rebound_choose_key_picks_and_keeps_focus_and_enter_is_left_alone() {
    let mut f = keyed_fixture(Some(tab_chooses()));
    f.h.press(KeyCode::Down);
    f.h.press(KeyCode::Tab);
    assert_eq!(f.chosen.get(), vec![1]);
    assert_eq!(f.h.document().focused(), field(&mut f));
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![1]);
}

#[test]
fn rebound_up_and_down_keys_move_the_highlight() {
    let ctrl = KeyModifiers::CONTROL;
    let mut f = keyed_fixture(Some(SuggestionKeys {
        up: vec![(KeyCode::Char('p'), ctrl)],
        down: vec![(KeyCode::Char('n'), ctrl)],
        ..SuggestionKeys::default()
    }));
    f.h.press_with(KeyCode::Char('n'), ctrl);
    f.h.press_with(KeyCode::Char('n'), ctrl);
    f.h.press_with(KeyCode::Char('p'), ctrl);
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![1]);
    f.h.press(KeyCode::Down);
    assert_ne!(f.h.document().focused(), field(&mut f));
}

#[test]
fn a_choose_key_with_nothing_matched_is_left_to_the_input() {
    let mut f = keyed_fixture(Some(tab_chooses()));
    f.h.type_text("zz");
    f.h.press(KeyCode::Tab);
    assert!(f.chosen.get().is_empty());
    assert_eq!(f.h.document().focused(), f.h.find_attr("test_id", "after"));
}

#[test]
fn the_pointer_over_a_row_writes_the_bound_highlight() {
    let bound = state(None);
    let mut f = bound_fixture(None, Some(bound));
    let (x, y) = f.h.find_text("Copy path").unwrap();
    f.h.hover(x, y);
    assert_eq!(bound.get(), Some(2));
}

#[test]
fn the_bound_highlight_follows_down_and_the_query_reset() {
    let bound = state(None);
    let mut f = bound_fixture(None, Some(bound));
    assert_eq!(bound.get(), Some(0));
    f.h.press(KeyCode::Down);
    assert_eq!(bound.get(), Some(1));
    f.h.type_text("c");
    let first = bound.get();
    assert!(first.is_some());
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![first.unwrap()]);
    f.h.type_text("zz");
    assert_eq!(bound.get(), None);
}

#[test]
fn the_app_writing_the_bound_highlight_moves_it_and_enter_chooses_that_item() {
    let bound = state(None);
    let mut f = bound_fixture(None, Some(bound));
    bound.set(Some(2));
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![2]);
    bound.set(Some(1));
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![2, 1]);
}

#[test]
fn an_initial_bound_value_naming_a_match_is_kept() {
    let bound = state(Some(2));
    let mut f = bound_fixture(None, Some(bound));
    assert_eq!(bound.get(), Some(2));
    f.h.press(KeyCode::Enter);
    assert_eq!(f.chosen.get(), vec![2]);
}

#[test]
fn a_bound_index_that_is_not_a_match_leaves_the_choose_key_to_the_input() {
    let bound = state(None);
    let mut f = bound_fixture(Some(tab_chooses()), Some(bound));
    // Item 3 is disabled.
    bound.set(Some(3));
    f.h.press(KeyCode::Tab);
    assert!(f.chosen.get().is_empty());
    assert_eq!(bound.get(), Some(3));
    assert_eq!(f.h.document().focused(), f.h.find_attr("test_id", "after"));
}

fn described() -> Vec<MenuItem> {
    let hinted = |label: &str, hint: String| MenuItem {
        hint,
        ..MenuItem::new(label)
    };
    vec![
        hinted("Open", "alpha".to_string()),
        hinted("Close", format!("bravo {}", "b".repeat(34))),
        hinted("Copy", format!("charlie {}", "c".repeat(292))),
    ]
}

/// Suggestions over a one-row field on a screen `width` columns wide.
fn hinted_harness(
    width: u16,
    query: &'static str,
    hints: SuggestionHints,
    max_width: Option<u16>,
) -> Harness {
    Harness::new(width, 12, move || {
        install_theme(Theme::dark());
        let field = node_ref();
        let mut column = Style::new();
        column.flex_direction(FlexDirection::Column);
        let mut wide = Style::new();
        wide.width(Length::Cells(10));
        wide.height(Length::Cells(1));
        view! {
            box {
                style: column.clone(),
                input { ref: field, style: wide.clone() },
                Suggestions {
                    items: described(),
                    query: query.to_string(),
                    open: true,
                    anchor: field,
                    input: field,
                    hints: hints,
                    max_width: max_width,
                    on_select: |_| {},
                },
            }
        }
    })
}

/// The columns from the first drawn cell to the last non-blank one of the row holding `needle`.
fn row_end(h: &mut Harness, needle: &str) -> usize {
    let (_, y) = h.find_text(needle).unwrap();
    h.row(y).trim_end().chars().count()
}

#[test]
fn descriptions_start_at_one_column_and_rows_end_inside_the_screen() {
    let mut h = hinted_harness(80, "", SuggestionHints::Descriptions, None);
    let x = h.find_text("alpha").unwrap().0;
    assert_eq!(h.find_text("bravo").unwrap().0, x);
    assert_eq!(h.find_text("charlie").unwrap().0, x);
    for needle in ["alpha", "bravo", "charlie"] {
        assert!(row_end(&mut h, needle) <= 80);
    }
    let (_, y) = h.find_text("charlie").unwrap();
    assert!(h.row(y).contains('…'));
    assert!(
        row_end(&mut h, "charlie") < 80,
        "the row ends before the edge"
    );
}

#[test]
fn max_width_caps_the_list_narrower_than_the_screen() {
    let mut h = hinted_harness(80, "", SuggestionHints::Descriptions, Some(40));
    assert!(row_end(&mut h, "bravo") <= 40);
    let (_, y) = h.find_text("charlie").unwrap();
    let row = h.row(y);
    assert!(row.trim_end().ends_with('…'), "{row:?}");
    assert!(row.trim_end().chars().count() <= 40);
}

#[test]
fn a_description_word_finds_an_item_under_descriptions_and_not_under_shortcuts() {
    let mut found = hinted_harness(80, "alph", SuggestionHints::Descriptions, None);
    assert!(found.find_text("Open").is_some());
    let mut missed = hinted_harness(80, "alph", SuggestionHints::Shortcuts, None);
    assert!(missed.find_text("Open").is_none());
    assert!(missed.find_text("No matches").is_some());
}

#[test]
fn a_resize_narrows_the_list() {
    let mut h = hinted_harness(80, "", SuggestionHints::Descriptions, None);
    let wide = row_end(&mut h, "charlie");
    h.resize(50, 12);
    let narrow = row_end(&mut h, "charlie");
    assert!(narrow < wide);
    assert!(narrow <= 50);
}

/// Suggestions on a [`TextInput`] or [`TextArea`] in a [`Modal`], whose own keys the open list
/// takes over.
mod on_fields {
    use tuidom::event::{KeyCode, KeyEvent};
    use tuidom::style::{FlexDirection, Style};
    use tuidom_ui::testing::Harness;
    use tuidom_ui::{NodeRef, Signal, node_ref, state, view};

    use super::items;
    use crate::modal::Modal;
    use crate::suggestions::Suggestions;
    use crate::text_area::{TextArea, VimMode};
    use crate::text_input::TextInput;
    use crate::theme::{Theme, install_theme};

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Field {
        Input,
        AreaSubmitting,
        Area,
        VimInsert,
        VimNormal,
    }

    const FIELDS: [Field; 5] = [
        Field::Input,
        Field::AreaSubmitting,
        Field::Area,
        Field::VimInsert,
        Field::VimNormal,
    ];

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Opened {
        FromStart,
        BeforeFirstKey,
        ByTyping,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum List {
        Open(Opened),
        Closed,
        /// No `Suggestions` mounted at all.
        Absent,
    }

    const KEYS: [KeyCode; 4] = [KeyCode::Enter, KeyCode::Up, KeyCode::Down, KeyCode::Esc];

    #[derive(Clone, Copy)]
    struct Signals {
        value: Signal<String>,
        flag: Signal<bool>,
        mode: Signal<VimMode>,
        highlight: Signal<Option<usize>>,
        chosen: Signal<Vec<usize>>,
        dismissed: Signal<u32>,
        submitted: Signal<u32>,
        form_submitted: Signal<u32>,
        form_dismissed: Signal<u32>,
        /// The keys reaching a listener around the field.
        outside: Signal<Vec<KeyCode>>,
    }

    /// What a key can change about a field and what is around it.
    #[derive(Debug, PartialEq)]
    struct Outcome {
        value: String,
        cursor: Option<usize>,
        mode: VimMode,
        submitted: u32,
        form_submitted: u32,
        form_dismissed: u32,
        outside: Vec<KeyCode>,
        focused: bool,
    }

    struct Fixture {
        h: Harness,
        field: NodeRef,
        s: Signals,
    }

    fn column() -> Style {
        let mut style = Style::new();
        style.flex_direction(FlexDirection::Column);
        style
    }

    impl Fixture {
        fn new(kind: Field, list: List) -> Self {
            let value = match kind {
                Field::Input => "one",
                _ => "one\ntwo\nsix",
            };
            let s = Signals {
                value: state(value.to_string()),
                flag: state(list == List::Open(Opened::FromStart)),
                mode: state(VimMode::Normal),
                highlight: state(None),
                chosen: state(Vec::new()),
                dismissed: state(0),
                submitted: state(0),
                form_submitted: state(0),
                form_dismissed: state(0),
                outside: state(Vec::new()),
            };
            let field = node_ref();
            let vim = matches!(kind, Field::VimInsert | Field::VimNormal);
            let mut h = Harness::new(40, 20, move || {
                install_theme(Theme::dark());
                let open = state(true);
                view! {
                    Modal {
                        open: open,
                        on_submit: move |()| s.form_submitted.update(|n| *n += 1),
                        on_dismiss: move |()| s.form_dismissed.update(|n| *n += 1),
                        box {
                            style: column(),
                            on_key_press: move |ev: &mut KeyEvent| s.outside.update(|k| k.push(ev.code)),
                            if kind == Field::Input {
                                TextInput {
                                    value: s.value,
                                    focus_ref: field,
                                    autofocus: true,
                                    on_submit: move |()| s.submitted.update(|n| *n += 1),
                                }
                            } else {
                                TextArea {
                                    value: s.value,
                                    focus_ref: field,
                                    autofocus: true,
                                    submit_on_enter: kind != Field::Area,
                                    vim: vim,
                                    vim_mode: s.mode,
                                    on_submit: move |()| s.submitted.update(|n| *n += 1),
                                }
                            },
                            if list != List::Absent {
                                Suggestions {
                                    items: items(),
                                    query: String::new(),
                                    open: s.flag.get() || s.value.get().contains('/'),
                                    anchor: field,
                                    input: field,
                                    highlight: Some(s.highlight),
                                    on_select: move |i| s.chosen.update(|c| c.push(i)),
                                    on_dismiss: move |()| s.dismissed.update(|n| *n += 1),
                                }
                            },
                        },
                    }
                }
            });
            h.screen();
            if kind == Field::VimInsert {
                s.mode.set(VimMode::Insert);
                h.screen();
            }
            let node = field.node().unwrap();
            assert_eq!(h.document().focused(), Some(node));
            // On the middle line, so that Up and Down have somewhere to go.
            let cursor = if kind == Field::Input { 1 } else { 5 };
            h.document().set_input_cursor(node, cursor).unwrap();
            h.screen();
            match list {
                List::Open(Opened::BeforeFirstKey) => s.flag.set(true),
                List::Open(Opened::ByTyping) => {
                    if kind == Field::VimNormal {
                        s.mode.set(VimMode::Insert);
                        h.screen();
                        h.press(KeyCode::Char('/'));
                        s.mode.set(VimMode::Normal);
                    } else {
                        h.press(KeyCode::Char('/'));
                    }
                }
                _ => {}
            }
            h.screen();
            s.outside.set(Vec::new());
            Self { h, field, s }
        }

        fn press(&mut self, key: KeyCode) -> Outcome {
            self.h.press(key);
            self.h.screen();
            self.outcome()
        }

        fn outcome(&mut self) -> Outcome {
            // Gone once a key has closed the modal.
            let node = self.field.node();
            let s = self.s;
            Outcome {
                value: s.value.get(),
                cursor: node.map(|node| self.h.document().input_cursor(node).unwrap()),
                mode: s.mode.get(),
                submitted: s.submitted.get(),
                form_submitted: s.form_submitted.get(),
                form_dismissed: s.form_dismissed.get(),
                outside: s.outside.get(),
                focused: node.is_some() && self.h.document().focused() == node,
            }
        }
    }

    #[test]
    fn an_open_list_takes_enter_up_down_and_escape_from_the_field() {
        let mut failures = Vec::new();
        for kind in FIELDS {
            for opened in [Opened::FromStart, Opened::BeforeFirstKey, Opened::ByTyping] {
                for key in KEYS {
                    let mut f = Fixture::new(kind, List::Open(opened));
                    // Up needs a highlight to move back from.
                    if key == KeyCode::Up {
                        f.press(KeyCode::Down);
                    }
                    let before = f.outcome();
                    let after = f.press(key);
                    let taken = match key {
                        KeyCode::Enter => f.s.chosen.get() == [0],
                        KeyCode::Up => f.s.highlight.get() == Some(0),
                        KeyCode::Down => f.s.highlight.get() == Some(1),
                        _ => f.s.dismissed.get() == 1,
                    };
                    if !taken || after != before {
                        failures.push(format!(
                            "{kind:?} {opened:?} {key:?}: list took it: {taken}, {after:?}"
                        ));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn a_closed_list_leaves_every_key_to_the_field() {
        for kind in FIELDS {
            for key in KEYS {
                let without = Fixture::new(kind, List::Absent).press(key);
                let closed = Fixture::new(kind, List::Closed).press(key);
                assert_eq!(closed, without, "{kind:?} {key:?}");
            }
        }
    }

    #[test]
    fn a_field_passes_on_the_keys_it_does_not_take() {
        for kind in FIELDS {
            for key in KEYS {
                // A submitting field takes Enter, and vim the keys it acts on.
                let taken = match kind {
                    Field::Input | Field::AreaSubmitting => key == KeyCode::Enter,
                    Field::Area => false,
                    Field::VimInsert => matches!(key, KeyCode::Enter | KeyCode::Esc),
                    // Vim has nothing to do with Escape in normal mode.
                    Field::VimNormal => key != KeyCode::Esc,
                };
                let outside = Fixture::new(kind, List::Absent).press(key).outside;
                let expected = if taken { vec![] } else { vec![key] };
                assert_eq!(outside, expected, "{kind:?} {key:?}");
            }
        }
    }
}

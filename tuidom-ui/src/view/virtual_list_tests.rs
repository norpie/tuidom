//! Keyed virtual lists: items inserted or removed before the window.

use tuidom::NodeId;
use tuidom::style::{Length, Style};

use super::{
    View, VirtualListRef, boxed, text, virtual_list, virtual_list_measured, virtual_list_ref,
};
use crate::testing::Harness;
use crate::{Signal, state, untracked};

/// Items with an id of 1000 or more are one cell tall, the rest two.
fn item(id: u32) -> View {
    let mut style = Style::new();
    style.height(Length::Cells(if id >= 1000 { 1 } else { 2 }));
    View::from(
        boxed()
            .style(style)
            .attr("id", id.to_string())
            .child(text(id.to_string())),
    )
}

fn list_style(follow_end: bool) -> Style {
    let mut style = Style::new();
    style.width(Length::Cells(6));
    style.height(Length::Cells(6));
    style.scroll_follow_end(follow_end);
    style
}

/// A 6x6 measured list of `ids`, keyed by id, each item estimated at `estimate` cells.
fn transcript(
    ids: Signal<Vec<u32>>,
    estimate: u16,
    follow_end: bool,
    list: VirtualListRef,
) -> Harness {
    Harness::new(6, 6, move || -> View {
        virtual_list_measured(
            list_style(follow_end),
            estimate,
            1,
            move || ids.with(Vec::len),
            move |i| item(untracked(|| ids.with(|ids| ids[i]))),
        )
        .key(move |i| ids.with(|ids| ids[i]))
        .list_ref(list)
        .into()
    })
}

fn container(list: VirtualListRef) -> NodeId {
    list.node().unwrap()
}

/// Scroll `list` until item `index` is in view at its measured height.
fn scroll_to_item(h: &mut Harness, list: VirtualListRef, index: usize) {
    for _ in 0..3 {
        assert!(list.scroll_into_view(index));
        h.screen();
    }
}

fn prepend(ids: Signal<Vec<u32>>, front: impl IntoIterator<Item = u32>) {
    ids.update(|ids| {
        let mut all = front.into_iter().collect::<Vec<_>>();
        all.append(ids);
        *ids = all;
    });
}

#[test]
fn items_put_in_front_leave_the_top_item_on_its_row_with_its_node() {
    let (ids, list) = (state((0..100).collect::<Vec<u32>>()), virtual_list_ref());
    let mut h = transcript(ids, 3, false, list);
    scroll_to_item(&mut h, list, 50);
    let at = h.find_text("50").unwrap();
    let node = h.find_attr("id", "50").unwrap();
    let offset = h.document().scroll_offset(container(list)).y;

    prepend(ids, 1000..1020);
    // The frame that lays the new items out already draws the item where it was.
    h.runtime().pump();
    h.runtime().render().unwrap();
    assert_eq!(h.runtime().get_cell(at.0, at.1).unwrap().text, "5");

    assert_eq!(h.find_text("50"), Some(at));
    assert_eq!(h.find_attr("id", "50"), Some(node));
    // Twenty items at their estimate of three went in front. Any measurement that stayed with its
    // index rather than its item would be taken again once on screen, and move the offset.
    assert_eq!(h.document().scroll_offset(container(list)).y, offset + 60);
}

#[test]
fn items_put_in_front_near_the_end_hold_the_view_from_the_first_frame() {
    let (ids, list) = (state((0..30).collect::<Vec<u32>>()), virtual_list_ref());
    let mut h = transcript(ids, 2, false, list);
    scroll_to_item(&mut h, list, 28);
    let at = h.find_text("28").unwrap();

    // The offset that holds the view is past the range the last layout measured, so it waits on
    // the next layout; the items mounted meanwhile have to be the ones it draws.
    prepend(ids, 1000..1020);
    h.runtime().pump();
    h.runtime().render().unwrap();
    assert_eq!(h.runtime().get_cell(at.0, at.1).unwrap().text, "2");
    assert_eq!(h.runtime().get_cell(at.0 + 1, at.1).unwrap().text, "8");
    assert_eq!(h.find_text("28"), Some(at));
}

#[test]
fn items_removed_in_front_leave_the_top_item_on_its_row_with_its_node() {
    let (ids, list) = (state((0..100).collect::<Vec<u32>>()), virtual_list_ref());
    let mut h = transcript(ids, 2, false, list);
    scroll_to_item(&mut h, list, 50);
    let at = h.find_text("50").unwrap();
    let node = h.find_attr("id", "50").unwrap();
    let offset = h.document().scroll_offset(container(list)).y;

    ids.update(|ids| {
        ids.drain(..10);
    });
    assert_eq!(h.find_text("50"), Some(at));
    assert_eq!(h.find_attr("id", "50"), Some(node));
    assert_eq!(h.document().scroll_offset(container(list)).y, offset - 20);
}

#[test]
fn a_removed_top_item_hands_the_view_to_the_next_on_screen() {
    let (ids, list) = (state((0..100).collect::<Vec<u32>>()), virtual_list_ref());
    let mut h = transcript(ids, 2, false, list);
    scroll_to_item(&mut h, list, 50);
    let at = h.find_text("50").unwrap();
    let top = word(&mut h, 0);

    let first: u32 = top.parse().unwrap();
    ids.update(|ids| ids.retain(|&id| id != first));
    assert_eq!(h.find_text("50"), Some(at));
}

#[test]
fn a_list_at_the_top_shows_items_put_in_front() {
    let (ids, list) = (state((0..100).collect::<Vec<u32>>()), virtual_list_ref());
    let mut h = transcript(ids, 2, false, list);
    assert_eq!(word(&mut h, 0), "0");

    prepend(ids, 1000..1005);
    assert_eq!(word(&mut h, 0), "1000");
    assert_eq!(h.document().scroll_offset(container(list)).y, 0);
}

#[test]
fn a_list_following_its_end_stays_there_through_a_prepend_and_follows_an_append() {
    let (ids, list) = (state((0..30).collect::<Vec<u32>>()), virtual_list_ref());
    let mut h = transcript(ids, 2, true, list);
    assert_eq!(word(&mut h, 4), "29");

    prepend(ids, 1000..1005);
    assert_eq!(word(&mut h, 4), "29");
    ids.update(|ids| ids.push(30));
    assert_eq!(word(&mut h, 4), "30");
    let doc = h.document().clone();
    let layout = doc.get_node(container(list)).unwrap().layout.unwrap();
    assert_eq!(doc.scroll_offset(container(list)).y, layout.max_scroll_y);
}

#[test]
fn a_list_following_its_end_scrolled_up_from_it_keeps_its_place() {
    let (ids, list) = (state((0..30).collect::<Vec<u32>>()), virtual_list_ref());
    let mut h = transcript(ids, 2, true, list);
    scroll_to_item(&mut h, list, 10);
    let at = h.find_text("10").unwrap();

    prepend(ids, 1000..1005);
    ids.update(|ids| ids.push(30));
    assert_eq!(h.find_text("10"), Some(at));
}

#[test]
fn a_changed_key_in_the_window_shows_its_own_item() {
    let (ids, list) = (state((0..100).collect::<Vec<u32>>()), virtual_list_ref());
    let mut h = transcript(ids, 2, false, list);
    scroll_to_item(&mut h, list, 50);
    let at = h.find_text("50").unwrap();

    ids.update(|ids| ids[50] = 500);
    assert_eq!(h.find_text("500"), Some(at));
    assert_eq!(h.find_attr("id", "50"), None);
}

#[test]
fn a_keyed_uniform_list_keeps_its_place_too() {
    let (ids, list) = (state((0..100).collect::<Vec<u32>>()), virtual_list_ref());
    let mut h = Harness::new(6, 6, move || -> View {
        virtual_list(
            list_style(false),
            1,
            1,
            move || ids.with(Vec::len),
            move |i| text(untracked(|| ids.with(|ids| ids[i])).to_string()).into(),
        )
        .key(move |i| ids.with(|ids| ids[i]))
        .list_ref(list)
        .into()
    });
    h.document().scroll_to(container(list), 0, 50).unwrap();
    assert_eq!(word(&mut h, 0), "50");

    prepend(ids, 1000..1020);
    assert_eq!(word(&mut h, 0), "50");
    assert_eq!(h.document().scroll_offset(container(list)).y, 70);
}

/// The first word on row `y`, which leaves out the scrollbar in the last column.
fn word(h: &mut Harness, y: u16) -> String {
    h.row(y).split_whitespace().next().unwrap_or("").to_string()
}

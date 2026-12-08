use super::*;

#[test]
fn each_tier_is_the_best_that_explains_the_match() {
    assert_eq!(matches("go", "Go to file"), Some(Tier::Prefix));
    assert_eq!(matches("file", "Go to file"), Some(Tier::WordStart));
    assert_eq!(matches("gtf", "Go to file"), Some(Tier::Initials));
    assert_eq!(matches("ile", "Go to file"), Some(Tier::Contiguous));
    assert_eq!(matches("gfl", "Go to file"), Some(Tier::Scattered));
}

#[test]
fn letters_out_of_order_do_not_match() {
    assert_eq!(matches("fg", "Go to file"), None);
    assert_eq!(matches("x", "Go to file"), None);
}

#[test]
fn a_word_starts_after_punctuation_and_at_a_lowercase_to_uppercase_step() {
    assert_eq!(matches("as", "saveAs"), Some(Tier::WordStart));
    assert_eq!(matches("sa", "saveAs"), Some(Tier::Prefix));
    assert_eq!(matches("pb", "open-project/build"), Some(Tier::Initials));
    assert_eq!(
        matches("build", "open-project/build"),
        Some(Tier::WordStart)
    );
}

#[test]
fn case_and_whitespace_are_ignored() {
    assert_eq!(matches("GO TO", "go to file"), Some(Tier::Prefix));
    assert_eq!(matches("goto", "Go to file"), Some(Tier::Prefix));
    assert_eq!(matches("to file", "Go to file"), Some(Tier::WordStart));
}

#[test]
fn non_ascii_labels_match_by_character() {
    assert_eq!(matches("éco", "Économie"), Some(Tier::Prefix));
    assert_eq!(matches("straße", "Große Straße"), Some(Tier::WordStart));
    assert_eq!(matches("日本", "東京 日本"), Some(Tier::WordStart));
}

#[test]
fn rank_orders_by_tier_and_keeps_order_within_one() {
    let labels = ["Profile", "Open file", "File menu", "Go to file", "Fill"];
    assert_eq!(rank("fil", labels), vec![2, 4, 1, 3, 0]);
}

#[test]
fn an_empty_query_keeps_every_label_in_order() {
    let labels = ["b", "a", "c"];
    assert_eq!(rank("", labels), vec![0, 1, 2]);
    assert_eq!(rank("  ", labels), vec![0, 1, 2]);
}

#[test]
fn rank_leaves_out_labels_that_do_not_match() {
    let labels = ["Save", "Open", "Save as"];
    assert_eq!(rank("sv", labels), vec![0, 2]);
}

#[test]
fn a_label_match_of_any_tier_ranks_above_every_hint_match() {
    let items = [
        ("Zed", "open the file"),
        ("Quit", "exit"),
        ("Fxixlxe", "nothing"),
        ("Other", "file"),
    ];
    assert_eq!(rank_with_hints("file", items), vec![2, 3, 0]);
}

#[test]
fn a_hint_matching_at_a_word_start_is_found_and_a_scattered_one_is_not() {
    let items = [
        ("Alpha", "Delete the old cache entries"),
        ("Beta", "Close every window and exit"),
        ("Gamma", "caches"),
    ];
    assert_eq!(rank_with_hints("cache", items), vec![2, 0]);
    assert_eq!(rank_with_hints("dtc", items), Vec::<usize>::new());
    assert_eq!(rank_with_hints("cew", items), Vec::<usize>::new());
}

#[test]
fn hint_matches_rank_by_tier_then_item_order() {
    let items = [("A", "xx the file"), ("B", "file"), ("C", "file x")];
    assert_eq!(rank_with_hints("file", items), vec![1, 2, 0]);
}

#[test]
fn an_empty_query_keeps_item_order_with_hints() {
    let items = [("B", "x"), ("A", "y"), ("C", "")];
    assert_eq!(rank_with_hints("", items), vec![0, 1, 2]);
}

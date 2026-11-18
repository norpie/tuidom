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

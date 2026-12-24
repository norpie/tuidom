//! Matching a typed query against labels, for lists filtered by typing: the ranking
//! [`Combobox`](crate::Combobox), [`CommandPalette`](crate::CommandPalette) and
//! [`Suggestions`](crate::Suggestions) filter with, for an app filtering its own.
//!
//! Case is ignored, and whitespace is ignored on both sides, so "go to" is a prefix of "Go to
//! file" and "goto" is too. A word starts at the first character, after anything but a letter
//! or digit, and at an uppercase letter after a lowercase one, so "fp" is the initials of
//! "FilePicker" and of "file_picker".

#[cfg(test)]
mod tests;

/// How well a query matches a label, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Tier {
    /// The label starts with the query.
    Prefix,
    /// The query appears unbroken, starting at the start of a word.
    WordStart,
    /// Every letter of the query starts a word, in order.
    Initials,
    /// The query appears unbroken.
    Contiguous,
    /// The query's letters appear in order.
    Scattered,
}

/// How `query` matches `label`, or `None` when its letters do not all appear in order.
pub fn matches(query: &str, label: &str) -> Option<Tier> {
    let query: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    let label = folded(label);
    let chars: Vec<char> = label.iter().map(|&(c, _)| c).collect();
    if !is_subsequence(&query, chars.iter().copied()) {
        return None;
    }
    let unbroken_at = |i: usize| chars[i..].starts_with(&query);
    let tier = if chars.starts_with(&query) {
        Tier::Prefix
    } else if (0..chars.len()).any(|i| label[i].1 && unbroken_at(i)) {
        Tier::WordStart
    } else if is_subsequence(
        &query,
        label.iter().filter(|(_, start)| *start).map(|&(c, _)| c),
    ) {
        Tier::Initials
    } else if (0..chars.len()).any(unbroken_at) {
        Tier::Contiguous
    } else {
        Tier::Scattered
    };
    Some(tier)
}

/// The indices of the `labels` `query` matches, best tier first and in their own order within a
/// tier. An empty query matches every label.
pub fn rank<'a>(query: &str, labels: impl IntoIterator<Item = &'a str>) -> Vec<usize> {
    let mut ranked: Vec<(Tier, usize)> = labels
        .into_iter()
        .enumerate()
        .filter_map(|(i, label)| matches(query, label).map(|tier| (tier, i)))
        .collect();
    ranked.sort_by_key(|&(tier, _)| tier);
    ranked.into_iter().map(|(_, i)| i).collect()
}

/// Like [`rank`] over `(label, hint)` pairs, with a weaker second chance for the hint: every
/// label match comes first, best tier first, then the items whose label does not match but whose
/// hint matches as a [`Tier::Prefix`] or [`Tier::WordStart`], in that order. Each tier keeps item
/// order. A hint's other tiers are dropped, since a long description holds the letters of almost
/// any short query scattered through it. An empty query matches every label, so keeps item order.
pub fn rank_with_hints<'a>(
    query: &str,
    items: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<usize> {
    let mut labels: Vec<(Tier, usize)> = Vec::new();
    let mut hints: Vec<(Tier, usize)> = Vec::new();
    for (i, (label, hint)) in items.into_iter().enumerate() {
        if let Some(tier) = matches(query, label) {
            labels.push((tier, i));
        } else if let Some(tier @ (Tier::Prefix | Tier::WordStart)) = matches(query, hint) {
            hints.push((tier, i));
        }
    }
    labels.sort_by_key(|&(tier, _)| tier);
    hints.sort_by_key(|&(tier, _)| tier);
    labels.into_iter().chain(hints).map(|(_, i)| i).collect()
}

/// `label` lowercased with its whitespace dropped, each character paired with whether it starts
/// a word: the first character, one after anything but a letter or digit, or an uppercase letter
/// after a lowercase one.
fn folded(label: &str) -> Vec<(char, bool)> {
    let mut folded = Vec::new();
    let mut previous: Option<char> = None;
    for c in label.chars() {
        let starts = match previous {
            None => true,
            Some(p) => !p.is_alphanumeric() || (p.is_lowercase() && c.is_uppercase()),
        };
        previous = Some(c);
        if c.is_whitespace() {
            continue;
        }
        for (k, lower) in c.to_lowercase().enumerate() {
            folded.push((lower, starts && k == 0));
        }
    }
    folded
}

fn is_subsequence(query: &[char], mut label: impl Iterator<Item = char>) -> bool {
    query.iter().all(|&q| label.any(|c| c == q))
}

use std::time::Duration;

use tuidom_ui::{View, view};

fn numbers() -> View {
    view! { text(vec![1, 2]) }
}

fn frames_of_numbers() -> View {
    view! { frames(vec![vec![1]], Duration::from_millis(80)) }
}

fn main() {}

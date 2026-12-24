use tuidom_ui_macros::component;

#[component]
fn Counter(start: i32, rest: ...) -> View {
    view! { text("x") }
}

fn main() {}

use tuidom_ui_macros::component;

#[component]
unsafe fn Counter(start: i32) -> View {
    view! { text("x") }
}

fn main() {}

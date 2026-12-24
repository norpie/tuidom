use tuidom_ui_macros::component;

#[component]
extern "C" fn Counter(start: i32) -> View {
    view! { text("x") }
}

fn main() {}

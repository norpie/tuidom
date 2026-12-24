use tuidom_ui_macros::component;

#[component]
fn Counter(#[serde(rename = "from")] start: i32) -> View {
    view! { text("x") }
}

fn main() {}

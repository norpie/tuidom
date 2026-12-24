use tuidom_ui_macros::component;

#[component]
fn Counter(start: i32) -> View
where
    i32: Copy,
{
    view! { text("x") }
}

fn main() {}

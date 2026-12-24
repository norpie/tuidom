use tuidom_ui_macros::component;

#[component(reactive)]
fn Clear(items: Vec<i32>, offset: i32) -> View {
    let clear = move || items[|i: &i32| *i == offset] = 0;
    view! { box { on_click: clear } }
}

fn main() {}

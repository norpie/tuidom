use tuidom_ui_macros::view;

fn main() {
    let _ = view! {
        box {
            box("a"),
        }
    };
    let _ = view! {
        box {
            input,
        }
    };
}

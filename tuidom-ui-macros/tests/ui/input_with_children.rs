use tuidom_ui_macros::view;

fn main() {
    let _ = view! {
        input {
            value: "a",
            text("b"),
        }
    };
}

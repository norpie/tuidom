use tuidom_ui_macros::view;

fn main() {
    let _ = view! {
        box {
            focusabel: true,
        }
    };
    let _ = view! {
        input {
            vaule: "a",
        }
    };
}

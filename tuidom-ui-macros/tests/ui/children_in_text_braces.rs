use tuidom_ui_macros::view;

fn main() {
    let _ = view! {
        box {
            text("a") { text("b") },
        }
    };
    let _ = view! {
        box {
            frames(["a", "b"], std::time::Duration::from_millis(80)) { text("b") },
        }
    };
}

use tuidom_ui_macros::view;

fn main() {
    let _ = view! {
        portal {
            "test_id": "save",
        }
    };
    let _ = view! {
        box {
            if true {
                "test_id": "save",
            }
        }
    };
    let _ = view! {
        box {
            text("a") { "test_id": "save" },
        }
    };
    let _ = view! {
        box {
            frames(["a", "b"], std::time::Duration::from_millis(80)) { "test_id": "save" },
        }
    };
}

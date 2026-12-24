use tuidom_ui_macros::view;

fn main() {
    let _ = view! {
        box {
            match 1 {
                _ => { "test_id": "save" },
            }
        }
    };
}

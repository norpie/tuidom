use tuidom_ui_macros::view;

fn main() {
    let _ = view! {
        span {
            focusabel: true,
        }
    };
    let _ = view! {
        box {
            tasks_pane,
        }
    };
    let _ = view! {
        box {
            tasks_pane(1),
        }
    };
    let _ = view! {
        box {
            children,
        }
    };
}

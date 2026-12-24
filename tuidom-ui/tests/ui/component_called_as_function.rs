use tuidom_ui::{View, component, text};

#[component]
fn Label(title: String) -> View {
    text(title.get()).into()
}

// The component's name is its props struct. The body is only reached through the builder.
fn main() {
    let _ = Label("title");
}

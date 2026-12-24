#![cfg_attr(not(doctest), doc = include_str!("../README.md"))]
#![warn(missing_docs)]

// Macros that need the framework belong here, and engine-level ones in `tuidom-macros`.
//
// `view!` lowers a template to `tuidom-ui` builder calls without analyzing whether expressions
// read signals: it dispatches on syntax only, and reads stay explicit. `#[component(reactive)]`
// is the one rewriting form: it turns a body's signal names into reads and writes, templates
// included, and the result is an ordinary body.

mod format_string;
mod path;
mod prop_docs;
mod reactive;

use path::{ui_path, ui_path_at};
use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::{ToTokens, format_ident, quote, quote_spanned};
use syn::ext::IdentExt;
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{
    Attribute, Expr, ExprLit, FnArg, Ident, ItemFn, Lit, LitStr, Meta, Pat, PatType, Signature,
    Token, Type, Visibility, braced, parenthesized,
};

/// Build a [`View`] from a Rust-like template.
///
/// The canonical counter — a focusable box, a key handler that mutates a signal, and a reactive
/// text hole reflecting it:
///
/// ```ignore
/// use tuidom_ui::view;
/// use tuidom::event::KeyCode;
///
/// let count = state(0i64);
/// let ui = view! {
///     box {
///         focusable: true,
///         on_key_press: move |ev| match ev.code {
///             KeyCode::Char('+') => count.update(|n| *n += 1),
///             KeyCode::Char('-') => count.update(|n| *n -= 1),
///             _ => {}
///         },
///
///         text("count: "),
///         text(count.get()),
///     }
/// };
/// ```
///
/// # Grammar
///
/// - **Elements** — `box { … }`, `input { … }`, `canvas { … }` and `image { … }`. Braces hold
///   a comma-separated mix of attributes and children; a nested element or `text(..)` is a
///   child. Only a `box` takes children.
/// - **Text** — `text("literal")` is a static node; `text(expr)` is a reactive hole updated in
///   place. `expr` is anything `ToString`, or a list of `Span`s (a `Vec`, array or slice) drawn
///   each in a style of its own; it is borrowed, not moved. A bare `"literal"` child is static
///   text.
///   `text(..) { style: s }` styles the node, always reactively. A text node inherits nothing
///   from its box, so this is how it gets a color other than the document's default
///   foreground, or bold, italic, and underline.
/// - **Attributes** — `key: value`, dispatched by key:
///   - `style:`, `focus_style:`, `active_style:`, `disabled_style:` — a whole `Style`, always
///     bound reactively.
///   - `focusable:`, `tab_stop:`, `disabled:`, and on `input` `multiline:` — a bool.
///   - An event key (`on_click:`, `on_focus:`, `on_input:`, … — one per `Element` listener
///     method) — a `|ev| …` or `|| …` closure.
///   - On `input` only: `value:` (stringified through `ToString`), `bind_value:` (a
///     `Signal<String>`, bound both ways), and `mask:` (an `Option<char>`). These and
///     `multiline:` are compile errors on `box`.
///   - On `canvas` only: `buffer:` — a `CanvasBuffer`, always bound reactively.
///   - On `image` only: `source:` — an `Arc<ImageData>`, and `fit:` — an `ImageFit`, both
///     always bound reactively.
///   - `ref:` — a `NodeRef`, filled with the element's node while it is mounted.
///   - `transitions:` — an iterable of `TransitionConfig`, evaluated once when the element is
///     built. A signal read there does not update the transitions, and inside an `if` or
///     `match` it would rebuild the branch.
///   - `trap_focus:` — a bool, evaluated once when the element is built. `true` traps focus
///     inside the element while it is mounted; its style must make it a stacking context.
///
///   A bare key the element does not know is a compile error. A key written as a string
///   literal (`"test_id": value`) is a string attribute, stringified through `ToString`.
/// - **View hole** — `{ expr }`, where `expr` is `Into<View>` (splat an iterable with
///   `{ fragment(iter) }`).
/// - **Control flow** — `if` / `else if` / `else`, `match scrutinee { pat => body, … }`, and
///   `each i, value in collection [key = …] { … }` (`_` for an unwanted binding). A `match`
///   arm's braces hold children as an `if`'s do, so `{}` renders nothing and a Rust expression
///   is `{ { expr } }`; an arm without braces is one child.
/// - **Frames** — `frames(list, interval)` cycles through `list`, one frame every `interval` (a
///   `Duration`), for a spinner. `list` is a `Vec`, array or slice of anything `ToString`, or of
///   span lists for frames drawn in spans; like `text(..)`'s value it is borrowed. An array of
///   string literals is static; any other list binds reactively, and so does the interval, setting
///   new frames or a new pace on the same node, which keeps its phase. `frames(..) { style: s }`
///   styles it, always reactively.
/// - **Portal** — `portal { … }` mounts its children as the last children of the document root,
///   so they draw over everything, while staying in the declaring component's scope. It takes
///   children only, no attributes.
///
/// # How it lowers
///
/// The macro emits absolute paths into `tuidom-ui`, under the name the calling crate's manifest
/// gives that dependency, so renaming it works.
///
/// Values dispatch on **literal-vs-expression**: a literal is applied once and statically,
/// anything else binds reactively (a `dyn_*` setter or a reactive text hole). A frames list
/// counts as a literal when it is an array of string literals; an interval never does. The exceptions follow
/// the key's type: a `Style` is never a literal, so the style keys always bind reactively; events
/// take their closure as the handler; `bind_value:` and `ref:` pass their handle through; and
/// `transitions:` and `trap_focus:` are applied once whatever they are. An `if`,
/// `match`, or view hole lowers to a single `dynamic` block, so a change to a condition re-runs
/// only that block and never its siblings. An `each` lowers to a keyed differ: a `key = …` clause
/// preserves item identity (and thus scroll/focus/transition state) across reorders, while an
/// unkeyed `each` keys by position — reusing nodes on append, but showing stale content if a value
/// at a stable index changes without a key. An item body is built once per key and updates only
/// through the signals it reads.
///
/// [`View`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/struct.View.html
#[proc_macro]
pub fn view(input: TokenStream) -> TokenStream {
    let node = syn::parse_macro_input!(input as Node);
    node.lower().into()
}

/// Turn a function into a reusable component.
///
/// A component is a `fn Name(props…) -> View` whose body builds a subtree. `#[component]`
/// rewrites it into a props struct named `Name`, which the [`view!`] macro builds when it sees
/// the component by name — PascalCase dispatches to a component, lowercase (`box`, `input`,
/// `text`) stays an engine element.
///
/// ```ignore
/// # use tuidom_ui::{component, view, state};
/// #[component]
/// fn Counter(start: i32) -> View {
///     // Each parameter arrives as a `Signal`: `start` is `Signal<i32>` inside the body.
///     let count = state(start.get());
///     view! {
///         box {
///             focusable: true,
///             text(count.get()),
///         }
///     }
/// }
///
/// // Instantiated in another template by name:
/// let ui = view! { Counter { start: 0 } };
/// ```
///
/// # Props are signals
///
/// Every ordinary parameter surfaces inside the body as a [`Signal`] of its declared type, not the plain
/// value. This is deliberate: a component's body runs once and its layout stays mounted across
/// prop changes, so a prop holding a plain value would render the one it was first given forever. As a signal, a prop change reruns only the bindings that read it.
///
/// At the call site `view!` decides how each prop value flows in by its **syntax**: a literal
/// (`start: 0`) seeds the signal once; any other expression (`start: base.get()`) stays synced to
/// a parent signal through an effect owned by the caller; and a **closure** is a callback prop
/// (below), never a signal. A signal prop given an expression must be `PartialEq`, so the sync
/// can skip unchanged values.
///
/// A string literal is converted with `From`, so `title: "Totals"` fills a `String` prop as
/// well as a `&'static str` one.
///
/// # Optional props
///
/// A parameter is required unless it opts out. `#[prop(default)]` falls back to
/// `Default::default()` when the call site omits it, `#[prop(default = expr)]` to `expr`, and a
/// bare `Option<T>` parameter defaults to `None`. Omitting a *required* prop is a compile error
/// naming the field — the generated builder simply has no `build` until every required prop is
/// set.
///
/// # Parameter attributes
///
/// Besides `#[prop]`, a parameter takes:
///
/// - **doc comments**, which document its setter and its line in the `# Props` list that ends the
///   struct's docs. The list has each prop's name, type and whether it is required, and is added
///   when the component has docs of its own.
/// - **`#[cfg]`**, which removes the prop, its setter and its binding when false.
/// - **lint levels** (`allow`, `expect`, `warn`, `deny`, `forbid`), which apply to the body's
///   binding.
///
/// Any other attribute is a compile error.
///
/// # Children
///
/// A `children: Children` parameter receives the instantiation's body nodes as a deferred thunk,
/// which the body places with `{ children }`. The container node keeps its identity — scroll,
/// focus, running transitions — while the children swap beneath it. `Children` is `Copy`, so it
/// can be placed inside `if`, `match`, `each`, or another component's children as it is. A
/// component with no `children` parameter rejects body nodes at compile time.
///
/// ```ignore
/// #[component]
/// fn Panel(title: String, children: Children) -> View {
///     view! { box { text(title.get()), { children } } }
/// }
/// // view! { Panel { title: heading.get(), Counter { start: 0 } } }
/// ```
///
/// # Slots
///
/// A component that places more than one piece of caller content takes further `Children`
/// parameters under other names. The caller fills each with an expression, usually a `view!`,
/// which becomes the slot's thunk: it is built where the body places the slot, like `children`.
/// A slot is required unless `#[prop(default)]` makes it empty.
///
/// ```ignore
/// #[component]
/// fn Columns(left: Children, right: Children) -> View {
///     view! { box { { left }, { right } } }
/// }
/// // view! { Columns { left: view! { text("a") }, right: view! { text("b") } } }
/// ```
///
/// # Callback props
///
/// A [`Callback<A>`] parameter is how a child talks back to its parent: the parent passes a
/// closure, the child invokes `on_x.call(arg)`. It is stored raw (not a signal), and `view!`
/// lowers a closure-valued prop to it automatically. A callback is required unless
/// `#[prop(default)]` gives it the no-op default. A callback already built (`on_x: handler`, with
/// `handler` a `Callback`) passes through as it is. A `Callback<A, R>` returns what the closure
/// does, so `render: move |i| view! { .. }` hands a `Callback<usize, View>` prop a row builder.
///
/// An `Option<Callback<A>>` parameter is stored raw too, and lets the component tell whether it
/// was given a handler. It takes a closure, a `Callback`, an `Option` of one or `None`, and is
/// `None` when the call site omits it.
///
/// # Derived props
///
/// A parameter declared [`Derived<T>`] takes the caller's derived itself, which the caller passes
/// by name (`total: total`). The body reads it like any other signal prop, a reactive body
/// included.
///
/// # Bound signal props
///
/// A parameter declared `Signal<T>` takes the caller's own signal rather than a signal synced from
/// it, so the component can write a value back: an input field updating the string its caller
/// holds. It is stored raw, the caller passes the signal by name (`value: name`), and both sides
/// see every write. `#[prop(default = state(..))]` gives the component a signal of its own when
/// the caller passes none.
///
/// ```ignore
/// #[component]
/// fn Toggle(on: Signal<bool>) -> View {
///     view! { box { focusable: true, on_click: move || on.update(|v| *v = !*v) } }
/// }
///
/// let dark = state(false);
/// let ui = view! { Toggle { on: dark } };
/// ```
///
/// # Node ref props
///
/// A [`NodeRef`] parameter is how a component exposes one of its nodes: the caller creates the
/// ref, passes it in, and the body binds it with `ref:`. Like a callback it is stored raw, and
/// `#[prop(default)]` gives a fresh ref the caller never sees, so the body can bind it either way.
/// A [`VirtualListRef`] or [`VirtualGridRef`] parameter works the same way, for a virtual list or
/// grid the component builds.
///
/// ```ignore
/// #[component]
/// fn Field(#[prop(default)] node_ref: NodeRef) -> View {
///     view! { input { ref: node_ref } }
/// }
///
/// let field = node_ref();
/// let ui = view! { Field { node_ref: field } };
/// // Later, from a handler: `field.focus()`.
/// ```
///
/// # Props outside a template
///
/// The component's name is its one public name: a struct holding the props, with a `builder()`,
/// which `view!` fills from the call site. The function itself cannot be called. The function's
/// doc comments and `#[deprecated]` go to the struct; its other attributes apply to the body.
///
/// A signal prop's setter takes a signal, and a bound `Signal<T>` parameter's setter takes the
/// caller's signal as a [`Bound`]. The struct implements [`ComponentProps`], and [`WithChildren`]
/// when the component takes `children`, so code can build props by hand, mount them with
/// `into_view`, and later `assign` newer ones from a clone kept before mounting. The mounted
/// component then updates through its signals without its body running again.
///
/// ```ignore
/// let props = Label::builder().text(state("draft".to_string())).build();
/// let ui = props.clone().into_view();
/// // Later:
/// props.assign(Label::builder().text(state("saved".to_string())).build());
/// ```
///
/// # What a component cannot be
///
/// The function cannot be `async` (start a task with `spawn`), `const`, `unsafe`, `extern` or
/// variadic, and cannot have generics or a `where` clause.
///
/// # Context and lifecycle
///
/// A component body runs inside its own owner scope, so the ambient runtime functions work with
/// nothing threaded: [`provide_context`]/[`use_context`] pass a value down a subtree without
/// prop-drilling, and [`on_mount`]/[`on_cleanup`] tie a side effect to the component's mount and
/// unmount. Context resolves up the scope chain from where content is mounted, so it reaches
/// content inside `if`, `match`, and `each`, and `{ children }` content sees the context of the
/// component that places it.
///
/// # Reactive bodies
///
/// `#[component(reactive)]` rewrites the body so its signals read and write as plain values.
/// The signals are the props other than children, callbacks and refs, and the `let`s
/// initialized with `state`, `derived` or `derived!` or written with a `Signal<T>` or
/// `Derived<T>` type; a binding of the same name hides one for its scope. A name used as a
/// value becomes `get()`, a method call or field access on it reads through `with`, and an
/// assignment becomes `set` or `update`. The signal's own methods pass through, so explicit
/// code stays valid. Templates are rewritten as well, where a text literal's `{name}` holes
/// update with the signals they name, and so are the standard expression macros. A bare name
/// passed as a component prop or to `bind_value:` stays a handle, and `signal!(name)` keeps
/// one anywhere else.
///
/// ```ignore
/// #[component(reactive)]
/// fn Counter(start: i32) -> View {
///     let count = state(start);
///     view! { box { on_click: move || count += 1, text("{count}") } }
/// }
/// ```
///
/// [`view!`]: macro.view.html
/// [`Signal`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/struct.Signal.html
/// [`Callback<A>`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/struct.Callback.html
/// [`NodeRef`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/struct.NodeRef.html
/// [`Derived<T>`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/struct.Derived.html
/// [`VirtualListRef`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/struct.VirtualListRef.html
/// [`VirtualGridRef`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/struct.VirtualGridRef.html
/// [`ComponentProps`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/trait.ComponentProps.html
/// [`Bound`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/struct.Bound.html
/// [`WithChildren`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/trait.WithChildren.html
/// [`provide_context`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/fn.provide_context.html
/// [`use_context`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/fn.use_context.html
/// [`on_mount`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/fn.on_mount.html
/// [`on_cleanup`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/fn.on_cleanup.html
#[proc_macro_attribute]
pub fn component(attr: TokenStream, item: TokenStream) -> TokenStream {
    let func = syn::parse_macro_input!(item as ItemFn);
    match parse_component_args(attr.into()).and_then(|reactive| expand_component(func, reactive)) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// Whether `#[component(..)]` asks for a reactive body. `reactive` is the only option.
fn parse_component_args(attr: TokenStream2) -> syn::Result<bool> {
    if attr.is_empty() {
        return Ok(false);
    }
    let option: Ident = syn::parse2(attr)?;
    if option == "reactive" {
        Ok(true)
    } else {
        Err(syn::Error::new_spanned(
            option,
            "unknown `component` option; expected `reactive`",
        ))
    }
}

/// One component parameter, classified for props-struct and builder generation.
struct PropSpec {
    /// The parameter name — the prop's field name and builder setter name.
    name: Ident,
    /// The full field type the prop is stored and set as: `Signal<T>` for an ordinary prop, or the
    /// raw declared type for a special prop like `children: Children`.
    field_ty: TokenStream2,
    /// What the setter takes, when that differs from `field_ty`: a declared `Signal<T>` is set
    /// through `Bound<T>` and unwrapped.
    bound: Option<TokenStream2>,
    /// `None` for a required prop; `Some(value)` for an optional one, holding the full default of
    /// type `field_ty` used when the call site omits it (already `state`-wrapped for signal props).
    default: Option<TokenStream2>,
    /// Whether the body sees the prop as a signal: everything but children, callbacks and refs.
    is_signal: bool,
    /// Whether `ComponentProps::assign` moves a newer value into it: a signal the props own,
    /// which a bound `Signal<T>` or a `Derived<T>` of the caller's is not.
    assigned: bool,
    /// The type as the parameter declares it.
    declared: Type,
    /// The predicate of each `#[cfg]` on the parameter.
    cfgs: Vec<TokenStream2>,
    /// The parameter's doc comments, which document its setter.
    docs: Vec<Attribute>,
    /// The parameter's lint levels, which apply to the body's binding.
    lints: Vec<Attribute>,
}

impl PropSpec {
    /// The `#[cfg]`s to repeat on everything generated for this prop.
    fn cfg_attrs(&self) -> TokenStream2 {
        let cfgs = &self.cfgs;
        quote! { #(#[cfg(#cfgs)])* }
    }

    /// The parameter's `#[cfg]`s as one predicate, or `None` when it has none.
    fn cfg_predicate(&self) -> Option<TokenStream2> {
        match self.cfgs.as_slice() {
            [] => None,
            [cfg] => Some(cfg.clone()),
            cfgs => Some(quote! { all(#(#cfgs),*) }),
        }
    }
}

/// Sort a parameter's attributes into the prop's `cfgs`, `docs` and `lints`; `#[prop]` is read by
/// [`parse_prop_default`]. Any other attribute would be dropped by the expansion, so is an error.
fn parse_param_attrs(
    attrs: &[Attribute],
) -> syn::Result<(Vec<TokenStream2>, Vec<Attribute>, Vec<Attribute>)> {
    const LINTS: &[&str] = &["allow", "expect", "warn", "deny", "forbid"];
    let (mut cfgs, mut docs, mut lints) = (Vec::new(), Vec::new(), Vec::new());
    for attr in attrs {
        let path = attr.path();
        if path.is_ident("cfg") {
            cfgs.push(attr.meta.require_list()?.tokens.clone());
        } else if path.is_ident("doc") {
            docs.push(attr.clone());
        } else if LINTS.iter().any(|lint| path.is_ident(lint)) {
            lints.push(attr.clone());
        } else if !path.is_ident("prop") {
            return Err(syn::Error::new_spanned(
                attr,
                "a component parameter takes only `#[prop(..)]`, `#[cfg(..)]`, doc comments and \
                 lint levels",
            ));
        }
    }
    Ok((cfgs, docs, lints))
}

/// The expansion turns the function into a struct and a body that `view!` calls directly, so
/// none of these has a meaning on it, and dropping one silently would mislead.
fn refuse_qualifiers(sig: &Signature) -> syn::Result<()> {
    let refuse = |token: &dyn ToTokens, what: &str| {
        Err(syn::Error::new_spanned(
            token,
            format!("a component cannot {what}"),
        ))
    };
    if let Some(token) = &sig.constness {
        return refuse(token, "be `const`");
    }
    if let Some(token) = &sig.asyncness {
        return refuse(token, "be `async`; start a task with `spawn`");
    }
    if let Some(token) = &sig.unsafety {
        return refuse(token, "be `unsafe`");
    }
    if let Some(abi) = &sig.abi {
        return refuse(abi, "be `extern`");
    }
    if let Some(variadic) = &sig.variadic {
        return refuse(&variadic.dots, "be variadic");
    }
    if let Some(clause) = &sig.generics.where_clause {
        return refuse(&clause.where_token, "have a `where` clause");
    }
    Ok(())
}

/// Rewrite a component function into its props struct, named after it, with a typestate builder
/// and the body behind `ComponentBody`.
///
/// Each parameter `name: T` becomes a `Signal<T>` field on the struct and a binding of the same
/// name destructured at the top of the body, so the body reads props as signals. Optionality
/// comes from `#[prop(default)]`, `#[prop(default = expr)]`, or an `Option<T>` type; everything
/// else is a required prop the call site must supply.
///
/// The builder, its markers and the impls are inside a `const _` block, so the struct is the only
/// name the component adds to its module.
///
/// The body is otherwise untouched, unless `reactive` asks for its signal names to be rewritten
/// into reads.
fn expand_component(func: ItemFn, reactive: bool) -> syn::Result<TokenStream2> {
    let sig = &func.sig;
    refuse_qualifiers(sig)?;
    if let Some(param) = sig.generics.params.first() {
        return Err(syn::Error::new_spanned(
            param,
            "generic components are not supported yet",
        ));
    }

    let (struct_attrs, body_attrs): (Vec<&Attribute>, Vec<&Attribute>) = func
        .attrs
        .iter()
        .partition(|a| a.path().is_ident("doc") || a.path().is_ident("deprecated"));
    let vis = &func.vis;
    let name = &sig.ident;
    let output = &sig.output;
    let ui = ui_path();

    let mut props = Vec::new();
    let mut saw_children = false;
    for input in &sig.inputs {
        let PatType {
            attrs: param_attrs,
            pat,
            ty,
            ..
        } = match input {
            FnArg::Typed(typed) => typed,
            FnArg::Receiver(recv) => {
                return Err(syn::Error::new_spanned(
                    recv,
                    "a component cannot take `self`",
                ));
            }
        };
        let Pat::Ident(pat_ident) = pat.as_ref() else {
            return Err(syn::Error::new_spanned(
                pat,
                "a component parameter must be a plain identifier",
            ));
        };
        let is_children = pat_ident.ident == "children";
        if is_children {
            // Two `children` parameters would emit a struct with a duplicate field — an error
            // pointing into generated code. Name it at the offending parameter instead.
            if saw_children {
                return Err(syn::Error::new_spanned(
                    pat_ident,
                    "a component may declare only one `children` parameter",
                ));
            }
            saw_children = true;
        }
        // Some parameter kinds are stored raw as their declared type rather than signal-wrapped,
        // because they carry structure, behavior, or identity, not a reactive value:
        //   - `children` — the deferred-child slot, always optional (empty when none is given).
        //   - a `Callback<A>` prop — a handler; required unless `#[prop(default)]` opts into the
        //     no-op default.
        //   - a `NodeRef`, `VirtualListRef` or `VirtualGridRef` prop — a ref the component binds;
        //     `#[prop(default)]` gives a fresh one.
        //   - an `Option<Callback<A>>` prop — a handler the component can tell is missing.
        //   - a `Derived<T>` prop — the caller's own derived, which the body still reads as a
        //     signal.
        //   - a `Children` prop under another name — a slot, filled by a `name: view! { .. }`
        //     expression; required unless `#[prop(default)]` makes it empty.
        //   - a `Signal<T>` prop — the caller's own signal, so the component can write it back.
        //     Its setter takes `Bound<T>` (see `prop.rs` for why).
        // All but `children` are detected syntactically by the type's last path segment (like
        // `Option`), so an alias of any would slip through — accepted.
        // Every other parameter is a signal prop, wrapped so the body reads it as `Signal<T>`.
        let bound = signal_value_type(ty).map(|inner| quote! { #ui::Bound<#inner> });
        let is_derived = last_segment(ty).is_some_and(|s| s.ident == "Derived");
        let is_signal = !is_children && !is_raw_prop_type(ty);
        let assigned = is_signal && bound.is_none() && !is_derived;
        let (field_ty, default) = if is_children {
            (
                quote! { #ty },
                Some(quote! { ::core::default::Default::default() }),
            )
        } else if is_raw_prop_type(ty) || bound.is_some() || is_derived {
            (quote! { #ty }, parse_prop_default(param_attrs, ty)?)
        } else {
            let value_default = parse_prop_default(param_attrs, ty)?;
            (
                quote! { #ui::Signal<#ty> },
                value_default.map(|v| quote! { #ui::state(#v) }),
            )
        };
        let (cfgs, docs, lints) = parse_param_attrs(param_attrs)?;
        props.push(PropSpec {
            name: pat_ident.ident.clone(),
            field_ty,
            bound,
            default,
            is_signal,
            assigned,
            declared: (**ty).clone(),
            cfgs,
            docs,
            lints,
        });
    }

    let mut block = func.block.clone();
    if reactive {
        let signals = props.iter().filter(|p| p.is_signal).map(|p| p.name.clone());
        reactive::rewrite_body(&mut block, signals)?;
    }

    let struct_fields = props.iter().map(|p| {
        let n = &p.name;
        let ty = &p.field_ty;
        let cfg = p.cfg_attrs();
        quote! { #cfg #n: #ty }
    });
    let builder = expand_props_builder(vis, name, &props);
    let props_impls = expand_props_impls(name, &props, saw_children);
    // A `let` each, all of it spanned at the name: a single struct pattern is spanned apart from
    // its bindings, and an unused one then also warns of `unused_assignments`, which the
    // parameter's own lint levels would not expect.
    let binds = props.iter().map(|p| {
        let n = &p.name;
        let cfg = p.cfg_attrs();
        let lints = &p.lints;
        quote_spanned! { n.span()=> #cfg #(#lints)* let #n = __props.#n; }
    });
    let no_binds = props.is_empty().then(|| quote! { let _ = __props; });
    // Only after docs of the component's own, so that `missing_docs` still reports one without.
    let props_section = struct_attrs
        .iter()
        .any(|a| a.path().is_ident("doc") && matches!(a.meta, Meta::NameValue(_)))
        .then(|| prop_docs::props_section(&props));
    // The impls name a deprecated struct, which would warn where it is declared.
    let allow_deprecated = struct_attrs
        .iter()
        .any(|a| a.path().is_ident("deprecated"))
        .then(|| quote! { #[allow(deprecated)] });

    Ok(quote! {
        #(#struct_attrs)*
        #props_section
        #[derive(Clone)]
        #vis struct #name {
            #(#struct_fields),*
        }

        #allow_deprecated
        const _: () = {
            #builder
            #props_impls

            impl #ui::__private::ComponentBody for #name {
                fn build_body(self) -> #ui::View {
                    #(#body_attrs)*
                    #[allow(non_snake_case)]
                    fn #name(__props: #name) #output {
                        #no_binds
                        #(#binds)*
                        #block
                    }
                    #ui::View::from(#name(self))
                }
            }
        };
    })
}

/// `ComponentProps` for the props struct, and `WithChildren` when the component takes `children`.
/// Only the component's own signal props are assigned; a bound `Signal<T>` or a `Derived<T>`
/// belongs to the caller.
fn expand_props_impls(name: &Ident, props: &[PropSpec], takes_children: bool) -> TokenStream2 {
    let ui = ui_path();
    let assigned: Vec<&PropSpec> = props.iter().filter(|p| p.assigned).collect();
    let assign_body = if assigned.is_empty() {
        quote! { let _ = next; }
    } else {
        // Every line may be `cfg`'d out, which would leave `next` unused.
        let used = assigned
            .iter()
            .any(|p| !p.cfgs.is_empty())
            .then(|| quote! { let _ = &next; });
        let lines = assigned.iter().map(|p| {
            let n = &p.name;
            let line = quote! {
                (&&#ui::__private::Assign(self.#n, next.#n)).assign();
            };
            if p.cfgs.is_empty() {
                line
            } else {
                // A block, since an attribute on a bare method call statement is unstable.
                let cfg = p.cfg_attrs();
                quote! { #cfg { #line } }
            }
        });
        quote! {
            #[allow(unused_imports)]
            use #ui::__private::{AssignAny as _, AssignEq as _};
            #used
            #ui::batch(|| {
                #(#lines)*
            });
        }
    };
    let with_children = props
        .iter()
        .find(|p| takes_children && p.name == "children");
    let with_children = with_children.map(|p| {
        let cfg = p.cfg_attrs();
        quote! {
            #cfg
            impl #ui::WithChildren for #name {
                fn set_children(&mut self, children: #ui::Children) {
                    self.children = children;
                }
            }
        }
    });
    quote! {
        impl #ui::ComponentProps for #name {
            fn assign(&self, next: Self) {
                #assign_body
            }

            fn into_view(self) -> #ui::View {
                #ui::component(move || {
                    #ui::__private::ComponentBody::build_body(self)
                })
            }
        }

        #with_children
    }
}

/// Classify one parameter's optionality from its `#[prop(...)]` attribute and type.
///
/// `#[prop(default)]` defaults to `Default::default()`, `#[prop(default = expr)]` to `expr`, and a
/// bare `Option<T>` parameter to `None`. Anything else is required (`Ok(None)`).
fn parse_prop_default(attrs: &[Attribute], ty: &Type) -> syn::Result<Option<TokenStream2>> {
    for attr in attrs {
        if !attr.path().is_ident("prop") {
            continue;
        }
        let mut default = None;
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("default") {
                if meta.input.peek(Token![=]) {
                    let expr: Expr = meta.value()?.parse()?;
                    default = Some(quote! { #expr });
                } else {
                    default = Some(quote! { ::core::default::Default::default() });
                }
                Ok(())
            } else {
                Err(meta.error("unknown `prop` option; expected `default` or `default = <expr>`"))
            }
        })?;
        return Ok(default);
    }
    if is_option_type(ty) {
        return Ok(Some(quote! { ::core::option::Option::None }));
    }
    Ok(None)
}

/// Whether a type is spelled `Option<..>` (by its last path segment). This is the "optional prop,
/// defaults to `None`" test — a conservative syntactic check, not a resolve.
fn is_option_type(ty: &Type) -> bool {
    matches!(ty, Type::Path(tp) if tp.path.segments.last().is_some_and(|s| s.ident == "Option"))
}

/// Whether a type is spelled `Callback<..>`, `Option<Callback<..>>`, `NodeRef`,
/// `VirtualListRef`, `VirtualGridRef`, or `Children` (by its last path segment). Such a prop is
/// stored raw rather than signal-wrapped; the check mirrors [`is_option_type`] — syntactic, so an
/// alias of any would not be recognized.
fn is_raw_prop_type(ty: &Type) -> bool {
    const RAW: &[&str] = &[
        "Callback",
        "NodeRef",
        "VirtualListRef",
        "VirtualGridRef",
        "Children",
    ];
    let optional_callback = is_option_type(ty)
        && type_argument(ty)
            .and_then(last_segment)
            .is_some_and(|s| s.ident == "Callback");
    optional_callback || last_segment(ty).is_some_and(|s| RAW.iter().any(|raw| s.ident == raw))
}

/// The `T` of a type spelled `Signal<T>` (by its last path segment), or `None` for any other type.
fn signal_value_type(ty: &Type) -> Option<&Type> {
    if last_segment(ty)?.ident != "Signal" {
        return None;
    }
    type_argument(ty)
}

fn last_segment(ty: &Type) -> Option<&syn::PathSegment> {
    match ty {
        Type::Path(tp) => tp.path.segments.last(),
        _ => None,
    }
}

/// The first type argument of a type's last path segment.
fn type_argument(ty: &Type) -> Option<&Type> {
    let syn::PathArguments::AngleBracketed(args) = &last_segment(ty)?.arguments else {
        return None;
    };
    match args.args.first()? {
        syn::GenericArgument::Type(inner) => Some(inner),
        _ => None,
    }
}

/// Generate the props struct's typestate builder and the constructor `Name::builder()`.
///
/// The builder carries one type parameter per **required** prop, each either an unset marker
/// (`Missing_field`) or set (`(Signal<T>,)`). A required setter transitions its own
/// parameter from unset to set while leaving the others generic, so props may be supplied in any
/// order; `build` exists only when every required parameter is set — so omitting one is a compile
/// error naming the field (through the marker type), never a runtime panic. Optional props are
/// stored as `Option` and filled with their default at `build`.
fn expand_props_builder(vis: &Visibility, name: &Ident, props: &[PropSpec]) -> TokenStream2 {
    let builder_name = format_ident!("{}Builder", name);
    // Generated docs, so a public component in a crate with `missing_docs` on builds cleanly.
    let builder_doc = format!("Builder for [`{name}`], with one setter per prop.");
    let start_doc = format!("Start building [`{name}`].");
    let setter_doc = |p: &PropSpec| -> TokenStream2 {
        let docs = &p.docs;
        if docs.is_empty() {
            let doc = format!("Set the `{}` prop.", p.name);
            quote! { #[doc = #doc] }
        } else {
            quote! { #(#docs)* }
        }
    };

    let required: Vec<&PropSpec> = props.iter().filter(|p| p.default.is_none()).collect();
    let optional: Vec<&PropSpec> = props.iter().filter(|p| p.default.is_some()).collect();

    // Per-required-field: a generic param, an unset marker type, and the set marker `(Signal<T>,)`.
    let gens: Vec<Ident> = (0..required.len())
        .map(|i| format_ident!("__M{i}"))
        .collect();
    let missing: Vec<Ident> = required
        .iter()
        .map(|p| format_ident!("Missing_{}", p.name))
        .collect();
    let set_markers: Vec<TokenStream2> = required
        .iter()
        .map(|p| {
            let ty = &p.field_ty;
            quote! { (#ty,) }
        })
        .collect();
    // What each required prop's marker is when `build` can be called. A generic argument cannot be
    // `cfg`'d, so a `cfg`'d prop goes through an alias: set when it exists, unset when not.
    let mut aliases = Vec::new();
    let built_markers: Vec<TokenStream2> = required
        .iter()
        .zip(set_markers.iter().zip(&missing))
        .map(|(p, (set, unset))| {
            let Some(cfg) = p.cfg_predicate() else {
                return set.clone();
            };
            let alias = format_ident!("Set_{}", p.name);
            aliases.push(quote! {
                #[cfg(#cfg)]
                #[allow(non_camel_case_types)]
                type #alias = #set;
                #[cfg(not(#cfg))]
                #[allow(non_camel_case_types)]
                type #alias = #unset;
            });
            quote! { #alias }
        })
        .collect();

    // Wrap a list of generic arguments in `<...>`, or nothing when there are no required props.
    let angle = |items: &[TokenStream2]| -> TokenStream2 {
        if items.is_empty() {
            quote! {}
        } else {
            quote! { <#(#items),*> }
        }
    };
    let gen_args: Vec<TokenStream2> = gens.iter().map(|g| quote! { #g }).collect();
    let missing_args: Vec<TokenStream2> = missing.iter().map(|m| quote! { #m }).collect();
    let impl_generics = angle(&gen_args);
    let builder_generic = angle(&gen_args);
    let builder_missing = angle(&missing_args);
    let builder_built = angle(&built_markers);

    let req_fields = required.iter().zip(&gens).map(|(p, g)| {
        let n = &p.name;
        // The field holds the generic even when the prop is `cfg`'d out, and is then never read.
        let allow = p
            .cfg_predicate()
            .map(|cfg| quote! { #[cfg_attr(not(#cfg), allow(dead_code))] });
        quote! { #allow #n: #g }
    });
    let opt_fields = optional.iter().map(|p| {
        let n = &p.name;
        let ty = &p.field_ty;
        let cfg = p.cfg_attrs();
        quote! { #cfg #n: ::core::option::Option<#ty> }
    });

    let req_init = required.iter().zip(&missing).map(|(p, m)| {
        let n = &p.name;
        quote! { #n: #m }
    });
    let opt_init = optional.iter().map(|p| {
        let n = &p.name;
        let cfg = p.cfg_attrs();
        quote! { #cfg #n: ::core::option::Option::None }
    });

    // The setter's parameter type, and how its value becomes the stored field.
    let setter_param = |p: &PropSpec| -> (TokenStream2, TokenStream2) {
        match &p.bound {
            Some(bound) => (bound.clone(), quote! { value.0 }),
            None => (p.field_ty.clone(), quote! { value }),
        }
    };

    let opt_setters = optional.iter().map(|p| {
        let n = &p.name;
        let (ty, value) = setter_param(p);
        let doc = setter_doc(p);
        let cfg = p.cfg_attrs();
        quote! {
            #cfg
            #doc
            #vis fn #n(mut self, value: #ty) -> Self {
                self.#n = ::core::option::Option::Some(#value);
                self
            }
        }
    });

    // One impl per required field, transitioning only that field's marker while the rest stay
    // generic — this is what lets the call site set required props in any order.
    let req_setters = (0..required.len()).map(|j| {
        let p = required[j];
        let n = &p.name;
        let (ty, value) = setter_param(p);

        let impl_gen = angle(
            &gens
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != j)
                .map(|(_, g)| quote! { #g })
                .collect::<Vec<_>>(),
        );
        let self_args: Vec<TokenStream2> = (0..required.len())
            .map(|i| {
                if i == j {
                    let m = &missing[j];
                    quote! { #m }
                } else {
                    let g = &gens[i];
                    quote! { #g }
                }
            })
            .collect();
        let ret_args: Vec<TokenStream2> = (0..required.len())
            .map(|i| {
                if i == j {
                    set_markers[j].clone()
                } else {
                    let g = &gens[i];
                    quote! { #g }
                }
            })
            .collect();
        let self_ty = angle(&self_args);
        let ret_ty = angle(&ret_args);

        let carry_req = required
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != j)
            .map(|(_, q)| {
                let qn = &q.name;
                quote! { #qn: self.#qn }
            });
        let carry_opt = optional.iter().map(|q| {
            let qn = &q.name;
            let cfg = q.cfg_attrs();
            quote! { #cfg #qn: self.#qn }
        });

        let doc = setter_doc(p);
        let cfg = p.cfg_attrs();
        quote! {
            #cfg
            impl #impl_gen #builder_name #self_ty {
                #doc
                #vis fn #n(self, value: #ty) -> #builder_name #ret_ty {
                    #builder_name {
                        #n: (#value,),
                        #(#carry_req,)*
                        #(#carry_opt,)*
                    }
                }
            }
        }
    });

    let build_req = required.iter().map(|p| {
        let n = &p.name;
        let cfg = p.cfg_attrs();
        quote! { #cfg #n: self.#n.0 }
    });
    let build_opt = props.iter().filter_map(|p| {
        let n = &p.name;
        let default = p.default.as_ref()?;
        let cfg = p.cfg_attrs();
        Some(quote! { #cfg #n: self.#n.unwrap_or_else(|| #default) })
    });

    let marker_defs = missing.iter().map(|m| {
        quote! {
            #[doc(hidden)]
            #[allow(non_camel_case_types)]
            #vis struct #m;
        }
    });

    quote! {
        #(#marker_defs)*

        #[doc = #builder_doc]
        #vis struct #builder_name #impl_generics {
            #(#req_fields,)*
            #(#opt_fields,)*
        }

        impl #name {
            #[doc = #start_doc]
            #vis fn builder() -> #builder_name #builder_missing {
                #builder_name {
                    #(#req_init,)*
                    #(#opt_init,)*
                }
            }
        }

        impl #impl_generics #builder_name #builder_generic {
            #(#opt_setters)*
        }

        #(#req_setters)*

        #(#aliases)*

        impl #builder_name #builder_built {
            /// Finish, once every required prop is set.
            #vis fn build(self) -> #name {
                #name {
                    #(#build_req,)*
                    #(#build_opt,)*
                }
            }
        }
    }
}

/// One node of a `view!` template.
enum Node {
    /// An element by name with its attributes and static children, e.g. `box { text("x") }`.
    Element {
        element: Element,
        attrs: Vec<Attr>,
        children: Vec<Node>,
    },
    /// A text node: `text(expr)`, optionally followed by `{ style: expr }`, or a bare
    /// string-literal child.
    Text { content: Expr, style: Option<Expr> },
    /// A frames node: `frames(list, interval)`, optionally followed by `{ style: expr }`.
    Frames {
        list: Expr,
        interval: Expr,
        style: Option<Expr>,
    },
    /// A reactive view hole: `{ expr }`, where `expr` is `Into<View>`.
    Hole(Expr),
    /// An `if` / `else if` / `else` chain. Boxed — a control-flow node dwarfs the others.
    If(Box<IfNode>),
    /// A `match` over a scrutinee.
    Match(Box<MatchNode>),
    /// An `each i, value in collection { … }` loop.
    Each(Box<EachNode>),
    /// A `portal { … }`, whose children mount under the document root.
    Portal(Vec<Node>),
    /// A component instance, e.g. `Counter { start: 0 }`. Dispatched from an element by the
    /// name's case — PascalCase is a component. `props` are written as attributes are; each
    /// becomes a field on the component's props struct. `children` are the body nodes,
    /// passed to the component's `children: Children` prop as a deferred thunk.
    Component {
        name: Ident,
        props: Vec<Prop>,
        children: Vec<Node>,
    },
}

/// One `key: value` attribute inside an element's braces.
struct Attr {
    key: Key,
    value: Expr,
}

/// An attribute's key: a name the element knows, or a quoted string attribute.
enum Key {
    Bare(Ident),
    Quoted(LitStr),
}

impl Key {
    fn span(&self) -> Span {
        match self {
            Key::Bare(name) => name.span(),
            Key::Quoted(key) => key.span(),
        }
    }

    /// Whether this is the bare key `name`.
    fn is(&self, name: &str) -> bool {
        matches!(self, Key::Bare(key) if key == name)
    }
}

/// One `name: value` prop inside a component's braces.
struct Prop {
    name: Ident,
    value: Expr,
}

/// An `if cond { … }` with an optional `else` tail.
struct IfNode {
    cond: Expr,
    then_branch: Vec<Node>,
    else_branch: Option<ElseBranch>,
}

/// The tail of an `if`: either a chained `else if` or a final `else` block.
enum ElseBranch {
    If(Box<IfNode>),
    Block(Vec<Node>),
}

/// A `match scrutinee { arm, … }`.
struct MatchNode {
    scrutinee: Expr,
    arms: Vec<MatchArm>,
}

/// One `pat [if guard] => body` arm. The body is a braced list of children, or one child node.
struct MatchArm {
    pat: Pat,
    guard: Option<Expr>,
    body: Vec<Node>,
}

/// An `each i, value in collection [key = …] { … }` loop. `i` binds the enumerate index and
/// `value` the item; either may be `_`. A `key = expr` clause makes the list keyed — items keep
/// their node identity across reorders; without it the enumerate index is the key, which reuses
/// nodes by position (correct for appends, stale on an unkeyed reorder).
struct EachNode {
    index_pat: Pat,
    value_pat: Pat,
    collection: Expr,
    key: Option<Expr>,
    body: Vec<Node>,
}

impl Parse for Node {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        // A bare string literal is a static text child: `box { "hi" }`.
        if input.peek(LitStr) {
            return Ok(Node::Text {
                content: input.parse()?,
                style: None,
            });
        }

        // A leading brace is a reactive view hole — `{ expr }` — lowered to a dynamic block.
        if input.peek(syn::token::Brace) {
            let content;
            braced!(content in input);
            return Ok(Node::Hole(content.parse()?));
        }

        if input.peek(Token![if]) {
            return Ok(Node::If(Box::new(parse_if(input)?)));
        }
        if input.peek(Token![match]) {
            return Ok(Node::Match(Box::new(parse_match(input)?)));
        }

        // Element names may be reserved words — `box` is one — so read them permissively
        // rather than as ordinary identifiers.
        let name = Ident::parse_any(input)?;
        let text = name.to_string();
        match text.as_str() {
            "text" => {
                let args;
                parenthesized!(args in input);
                let content = args.parse()?;
                let style = parse_node_style(input, "text")?;
                Ok(Node::Text { content, style })
            }
            "frames" => {
                let args;
                parenthesized!(args in input);
                let shape = "`frames` takes a frame list and an interval: `frames(list, interval)`";
                let list = args.parse()?;
                if !args.peek(Token![,]) {
                    return Err(syn::Error::new(name.span(), shape));
                }
                args.parse::<Token![,]>()?;
                let interval = args.parse()?;
                if args.peek(Token![,]) {
                    args.parse::<Token![,]>()?;
                }
                if !args.is_empty() {
                    return Err(args.error(shape));
                }
                let style = parse_node_style(input, "frames")?;
                Ok(Node::Frames {
                    list,
                    interval,
                    style,
                })
            }
            "else" => Err(syn::Error::new(
                name.span(),
                "`else` here has no matching `if`",
            )),
            "each" => Ok(Node::Each(Box::new(parse_each(input)?))),
            "portal" => {
                let body;
                braced!(body in input);
                let Body {
                    attrs, children, ..
                } = parse_body(&body)?;
                if let Some(attr) = attrs.first() {
                    return Err(syn::Error::new(
                        attr.key.span(),
                        "`portal` takes no attributes; put them on an element inside it",
                    ));
                }
                Ok(Node::Portal(children))
            }
            // PascalCase is a component instance; lowercase is an engine element. The case split
            // is the Rust convention and needs no new sigil to tell `Counter {…}` from `box {…}`.
            _ if is_pascal_case(&name) => {
                let body;
                braced!(body in input);
                let Body {
                    attrs, children, ..
                } = parse_body(&body)?;
                let props = attrs
                    .into_iter()
                    .map(component_prop)
                    .collect::<syn::Result<_>>()?;
                Ok(Node::Component {
                    name,
                    props,
                    children,
                })
            }
            _ => {
                let braced = input.peek(syn::token::Brace);
                let Some(element) = Element::from_name(&text) else {
                    let hint = if braced {
                        String::new()
                    } else {
                        let call = if input.peek(syn::token::Paren) {
                            "(..)"
                        } else {
                            ""
                        };
                        format!("; a Rust expression goes in braces, `{{ {text}{call} }}`")
                    };
                    return Err(syn::Error::new(
                        name.span(),
                        format!("unknown element `{text}`{hint}"),
                    ));
                };
                if !braced {
                    return Err(syn::Error::new(
                        name.span(),
                        format!(
                            "`{text}` takes its attributes and children in braces, \
                             `{text} {{ .. }}`"
                        ),
                    ));
                }
                let body;
                braced!(body in input);
                let Body {
                    attrs,
                    children,
                    first_child,
                } = parse_body(&body)?;
                for attr in &attrs {
                    element.check(&attr.key)?;
                }
                if element != Element::Box
                    && let Some(child) = first_child
                {
                    return Err(syn::Error::new(
                        child,
                        format!("`{text}` takes no children"),
                    ));
                }
                Ok(Node::Element {
                    element,
                    attrs,
                    children,
                })
            }
        }
    }
}

fn component_prop(attr: Attr) -> syn::Result<Prop> {
    let name = match attr.key {
        Key::Bare(name) => name,
        Key::Quoted(key) => {
            return Err(syn::Error::new(
                key.span(),
                "a component takes props, not attributes; a quoted key goes on an element",
            ));
        }
    };
    // Children are passed as body nodes, which the lowering hands to the `children` prop. A
    // `children:` attribute would be the same thing spelled two ways, so reject it rather than
    // let both paths fight over the one slot.
    if name == "children" {
        return Err(syn::Error::new(
            name.span(),
            "pass children as body nodes (`Comp { child, … }`), not a `children:` attribute",
        ));
    }
    Ok(Prop {
        name,
        value: attr.value,
    })
}

/// Whether a name is PascalCase — its first character an ASCII uppercase letter. This is how
/// `view!` tells a component instance from an engine element.
fn is_pascal_case(name: &Ident) -> bool {
    name.to_string()
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_uppercase())
}

/// Parse `if cond { … } [else …]`. The condition is parsed without eager brace consumption, so
/// the block that follows is the body rather than a struct literal — matching Rust's own rule.
fn parse_if(input: ParseStream) -> syn::Result<IfNode> {
    input.parse::<Token![if]>()?;
    let cond = Expr::parse_without_eager_brace(input)?;
    let then_branch = parse_child_block(input)?;
    let else_branch = if input.peek(Token![else]) {
        input.parse::<Token![else]>()?;
        if input.peek(Token![if]) {
            Some(ElseBranch::If(Box::new(parse_if(input)?)))
        } else {
            Some(ElseBranch::Block(parse_child_block(input)?))
        }
    } else {
        None
    };
    Ok(IfNode {
        cond,
        then_branch,
        else_branch,
    })
}

/// Parse `match scrutinee { pat [if guard] => body, … }`. Commas between arms are optional, as
/// in Rust. Braces after `=>` are a child block, as an `if`'s are.
fn parse_match(input: ParseStream) -> syn::Result<MatchNode> {
    input.parse::<Token![match]>()?;
    let scrutinee = Expr::parse_without_eager_brace(input)?;
    let arms_body;
    braced!(arms_body in input);
    let mut arms = Vec::new();
    while !arms_body.is_empty() {
        let pat = Pat::parse_multi_with_leading_vert(&arms_body)?;
        let guard = if arms_body.peek(Token![if]) {
            arms_body.parse::<Token![if]>()?;
            Some(arms_body.parse::<Expr>()?)
        } else {
            None
        };
        arms_body.parse::<Token![=>]>()?;
        let body = if arms_body.peek(syn::token::Brace) {
            parse_child_block(&arms_body)?
        } else {
            vec![arms_body.parse()?]
        };
        arms.push(MatchArm { pat, guard, body });
        if arms_body.peek(Token![,]) {
            arms_body.parse::<Token![,]>()?;
        }
    }
    Ok(MatchNode { scrutinee, arms })
}

/// Parse `i, value in collection [key = expr] { … }`, positioned just after the `each`
/// identifier. Either pattern may be `_`. A `key = expr` clause, when present, is what makes the
/// list keyed; its expression may read the index and value bindings.
fn parse_each(input: ParseStream) -> syn::Result<EachNode> {
    let index_pat = Pat::parse_single(input)?;
    input.parse::<Token![,]>()?;
    let value_pat = Pat::parse_single(input)?;
    input.parse::<Token![in]>()?;
    let collection = Expr::parse_without_eager_brace(input)?;

    // After the collection comes either the item block or a `key = …` clause. Anything else is
    // a mistake worth naming rather than letting `braced!` report a bare "expected `{`".
    let mut key = None;
    if !input.peek(syn::token::Brace) {
        let kw = input.parse::<Ident>()?;
        if kw != "key" {
            return Err(syn::Error::new(
                kw.span(),
                "expected `key = …` or the item block `{ … }` after the `each` collection",
            ));
        }
        input.parse::<Token![=]>()?;
        key = Some(Expr::parse_without_eager_brace(input)?);
    }

    let body = parse_child_block(input)?;
    Ok(EachNode {
        index_pat,
        value_pat,
        collection,
        key,
        body,
    })
}

/// Parse a braced list of children — an `if`/`else` branch or an `each` item template.
/// Attributes have no element to attach to here, so they are rejected at the offending key.
fn parse_child_block(input: ParseStream) -> syn::Result<Vec<Node>> {
    let body;
    braced!(body in input);
    let Body {
        attrs, children, ..
    } = parse_body(&body)?;
    if let Some(attr) = attrs.first() {
        return Err(syn::Error::new(
            attr.key.span(),
            "an attribute has no element to attach to inside a control-flow block",
        ));
    }
    Ok(children)
}

/// The optional braces after `text(..)` or `frames(..)`, which hold a `style:` key and nothing
/// else. `kind` names the node in errors.
fn parse_node_style(input: ParseStream, kind: &str) -> syn::Result<Option<Expr>> {
    if !input.peek(syn::token::Brace) {
        return Ok(None);
    }
    let body;
    braced!(body in input);
    let message = format!("a {kind} node's braces take only `style:`");
    if !body.peek2(Token![:]) || body.peek(LitStr) {
        return Err(body.error(&message));
    }
    let name = body.call(Ident::parse_any)?;
    if name != "style" {
        return Err(syn::Error::new(name.span(), &message));
    }
    body.parse::<Token![:]>()?;
    let style = body.parse()?;
    if body.peek(Token![,]) {
        body.parse::<Token![,]>()?;
    }
    if !body.is_empty() {
        return Err(body.error(&message));
    }
    Ok(Some(style))
}

/// What a pair of braces holds.
struct Body {
    attrs: Vec<Attr>,
    children: Vec<Node>,
    first_child: Option<Span>,
}

/// Parse the comma-separated entries inside an element's braces into its attributes and its
/// children. A `key: value` entry, whose key is a name or a string literal, is an attribute —
/// detected by the colon as its second token, so the split holds whether or not the key is a
/// keyword — and everything else is a child node. What keys are allowed is the caller's check.
fn parse_body(body: ParseStream) -> syn::Result<Body> {
    let mut attrs = Vec::new();
    let mut children = Vec::new();
    let mut first_child = None;
    while !body.is_empty() {
        if body.peek2(Token![:]) {
            let key = if body.peek(LitStr) {
                Key::Quoted(body.parse()?)
            } else {
                Key::Bare(body.call(Ident::parse_any)?)
            };
            body.parse::<Token![:]>()?;
            let value: Expr = body.parse()?;
            attrs.push(Attr { key, value });
        } else {
            first_child.get_or_insert_with(|| body.span());
            children.push(body.parse()?);
        }
        if body.is_empty() {
            break;
        }
        body.parse::<Token![,]>()?;
    }
    Ok(Body {
        attrs,
        children,
        first_child,
    })
}

/// The `on_*` listener methods `Element` has. The view layer generates them from its own table,
/// which this crate cannot import, so the two lists are kept in step by hand and a `view!` test
/// that uses every name.
const KNOWN_EVENTS: &[&str] = &[
    "on_click",
    "on_key_press",
    "on_mouse_down",
    "on_mouse_up",
    "on_focus",
    "on_blur",
    "on_press_outside",
    "on_hover_outside",
    "on_pointer_move",
    "on_drag",
    "on_selection_press",
    "on_wheel",
    "on_scroll",
    "on_size_change",
    "on_input",
    "on_transition_end",
    "on_animation_end",
    "on_animation_iteration",
];

fn is_known_event(name: &str) -> bool {
    KNOWN_EVENTS.contains(&name)
}

/// The attribute names every element takes, besides its events.
const COMMON_KEYS: &[&str] = &[
    "style",
    "focus_style",
    "active_style",
    "disabled_style",
    "focusable",
    "tab_stop",
    "disabled",
    "ref",
    "transitions",
    "trap_focus",
];

/// The elements `view!` builds.
#[derive(Clone, Copy, PartialEq)]
enum Element {
    Box,
    Input,
    Canvas,
    Image,
}

impl Element {
    const ALL: [Element; 4] = [Self::Box, Self::Input, Self::Canvas, Self::Image];

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|element| element.name() == name)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Box => "box",
            Self::Input => "input",
            Self::Canvas => "canvas",
            Self::Image => "image",
        }
    }

    /// The attribute names only this element takes.
    fn own_keys(self) -> &'static [&'static str] {
        match self {
            Self::Box => &[],
            Self::Input => &["value", "bind_value", "multiline", "mask"],
            Self::Canvas => &["buffer"],
            Self::Image => &["source", "fit"],
        }
    }

    fn ctor(self) -> TokenStream2 {
        let ui = ui_path();
        match self {
            Self::Box => quote! { #ui::boxed() },
            Self::Input => quote! { #ui::input() },
            Self::Canvas => quote! { #ui::canvas() },
            Self::Image => quote! { #ui::image() },
        }
    }

    /// Refuse a key this element doesn't take.
    fn check(self, key: &Key) -> syn::Result<()> {
        let name = match key {
            Key::Quoted(key) if key.value().is_empty() => {
                return Err(syn::Error::new(
                    key.span(),
                    "an attribute key cannot be empty",
                ));
            }
            Key::Quoted(_) => return Ok(()),
            Key::Bare(name) => name,
        };
        let text = name.to_string();
        let known = |keys: &[&str]| keys.contains(&text.as_str());
        if known(COMMON_KEYS) || known(self.own_keys()) || is_known_event(&text) {
            return Ok(());
        }
        let list = |keys: &[&str]| {
            keys.iter()
                .map(|key| format!("`{key}`"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let element = self.name();
        let other = Self::ALL.into_iter().find(|other| known(other.own_keys()));
        let message = if let Some(other) = other {
            format!(
                "`{text}` applies only to `{}`, not `{element}`",
                other.name()
            )
        } else if text.starts_with("on_") {
            format!(
                "unknown event handler `{text}`; elements take {}",
                list(KNOWN_EVENTS)
            )
        } else {
            format!(
                "unknown attribute `{text}` on `{element}`; a string attribute takes a quoted \
                 key, `\"{text}\": ..`; `{element}` takes {} and the `on_*` events",
                list(&[COMMON_KEYS, self.own_keys()].concat())
            )
        };
        Err(syn::Error::new(name.span(), message))
    }
}

impl Node {
    /// The template as a `View` expression.
    fn lower(&self) -> TokenStream2 {
        let ui = ui_path();
        let expr = self.expand();
        quote! { #ui::View::from(#expr) }
    }

    fn expand(&self) -> TokenStream2 {
        let ui = ui_path();
        match self {
            Node::Text { content, style } => {
                let text = text_node(content);
                match style {
                    Some(style) => quote! { #text.dyn_style(move || #style) },
                    None => text,
                }
            }
            Node::Frames {
                list,
                interval,
                style,
            } => {
                let frames = frames_node(list, interval);
                match style {
                    Some(style) => quote! { #frames.dyn_style(move || #style) },
                    None => frames,
                }
            }
            Node::Hole(expr) => {
                quote! { #ui::dynamic(move || #ui::View::from(#expr)) }
            }
            Node::Portal(children) => {
                let content = child_list_to_view(children);
                quote! { #ui::portal(#content) }
            }
            Node::If(node) => {
                let body = expand_if(node);
                quote! { #ui::dynamic(move || #body) }
            }
            Node::Match(node) => {
                let body = expand_match(node);
                quote! { #ui::dynamic(move || #body) }
            }
            Node::Each(node) => {
                let index = &node.index_pat;
                let value = &node.value_pat;
                let collection = &node.collection;
                let item = child_list_to_view(&node.body);
                // Both forms lower to the same `keyed` differ, which reuses the node a surviving
                // key already owns instead of rebuilding. A `key = …` clause supplies the key and
                // the list preserves item identity across reorders; without one the enumerate index
                // is the key, reusing nodes by position — cheap and correct for appends, but stale
                // if items reorder or a value at a stable index changes without a key. Either way
                // an item body is built once per key and updates only through the signals it reads.
                match &node.key {
                    Some(key) => quote! {
                        #ui::keyed(move || {
                            ::std::iter::IntoIterator::into_iter(#collection)
                                .enumerate()
                                .map(move |(#index, #value)| {
                                    // The key is computed before `value` moves into the item body,
                                    // so `key = value.id` borrows it and the body still owns it.
                                    let __key = #key;
                                    (__key, move || #item)
                                })
                        })
                    },
                    None => quote! {
                        #ui::keyed(move || {
                            ::std::iter::IntoIterator::into_iter(#collection)
                                .enumerate()
                                .map(move |(__index, #value)| {
                                    // Key by position. The index is rebound inside the body so the
                                    // user's `i` binding is in scope even though the key owns it too
                                    // (a `usize` is `Copy`).
                                    (__index, move || {
                                        let #index = __index;
                                        #item
                                    })
                                })
                        })
                    },
                }
            }
            Node::Component {
                name,
                props,
                children,
            } => {
                // Each supplied prop becomes a builder setter call; `build` fills omitted optional
                // props and refuses (at compile time) a missing required one. An unknown prop is a
                // call to a setter that does not exist — a compile error naming it at the call site.
                let setters = props.iter().map(|prop| {
                    let field = &prop.name;
                    let init = prop_init(&prop.value);
                    quote! { .#field(#init) }
                });
                // Body nodes feed the `children` prop as a deferred, re-runnable thunk. Absent
                // children leave the setter uncalled, so the component's `children` default (empty)
                // stands; children given to a component with no `children` prop are a `.children`
                // call to a setter that does not exist. Spanned at the component name so that "no
                // method named `children`" points at `Foo`, reading as "Foo takes no children".
                let children_setter = if children.is_empty() {
                    quote! {}
                } else {
                    let body = child_list_to_view(children);
                    let ui = ui_path_at(name.span());
                    quote_spanned! { name.span() =>
                        .children(#ui::Children::new(move || #body))
                    }
                };
                // Span `build` at the component name too: a missing required prop makes `build`
                // resolve on an unfinished builder type whose name encodes the absent field
                // (`Missing_bar`), and that error should land on `Foo`.
                let build = quote_spanned! { name.span() => .build() };
                // `component` defers the body to mount time under the component's own scope; the
                // builder — every prop signal and any syncing effect — runs there too, so it all
                // belongs to that scope and is freed when the component unmounts.
                // `name` keeps its span, so a PascalCase name that is not in scope is reported
                // at the user's `Foo`.
                quote! {
                    #ui::component(move || {
                        #ui::__private::ComponentBody::build_body(
                            #name::builder() #(#setters)* #children_setter #build
                        )
                    })
                }
            }
            Node::Element {
                element,
                attrs,
                children,
            } => {
                let ctor = element.ctor();
                let attrs = attrs.iter().map(Attr::expand);
                let children = children.iter().map(|child| {
                    let view = child.expand();
                    quote! { .child(#view) }
                });
                quote! { #ctor #(#attrs)* #(#children)* }
            }
        }
    }
}

/// Lower one component prop's value to what its builder setter receives, splitting on syntax the
/// same way `view!` dispatches everywhere.
///
/// - A **closure** is a *callback* prop: the parent hands the child behavior, not a reactive
///   value, so it lowers to a raw [`Callback`] — never a signal, never a syncing effect. A
///   zero-argument closure is widened to ignore the callback's argument, exactly as an event
///   handler's `||` normalizes to `|_|`. (A closure is never a valid *data* prop, so this dispatch
///   never steals one — a `Signal<T>` prop's `T` could not be a closure.) The callback goes
///   through `From`, so it fills an `Option<Callback>` prop as well as a `Callback` one.
/// - A **literal** seeds a plain signal once (`state(value)`) — it never changes, so it needs no
///   effect. A string literal is converted with `From` first, so it fills a `String` prop too.
///   Other literals are not, which lets a number take the prop's type.
/// - **Anything else** is captured as `move || expr` and handed to `prop_expr`, whose return type
///   is the setter's parameter type, so the prop's type picks the conversion. A signal prop stays
///   synced to the expression through an effect: the closure seeds the signal and reruns on every
///   dependency change, so the expression appears once in the source (no double-move) and picks
///   up parent-signal changes without re-running the component body. Its type must be `PartialEq`
///   (for the equality-skipping `set`); a literal prop escapes that, since it is never set. A raw
///   prop (a callback, a ref, a `Derived`) takes the closure's value once, so one held in a
///   variable passes straight through.
///
/// [`Callback`]: https://docs.rs/tuidom-ui/latest/tuidom_ui/struct.Callback.html
fn prop_init(value: &Expr) -> TokenStream2 {
    let ui = ui_path();
    if let Expr::Closure(_) = value {
        let handler = event_handler(value);
        quote! { ::core::convert::From::from(#ui::Callback::new(#handler)) }
    } else if is_str_literal(value) {
        // Errors point at the literal, while the macro's hygiene keeps clippy from reporting the
        // conversion of a `&str` prop into itself.
        let span = value.span().resolved_at(Span::call_site());
        let ui = ui_path_at(span);
        quote_spanned! { span =>
            #ui::state(::core::convert::From::from(#value))
        }
    } else if is_literal(value) {
        quote! { #ui::state(#value) }
    } else {
        quote! { #ui::__private::prop_expr(move || #value) }
    }
}

/// Whether an expression is a literal — an integer, float, string, bool, or char literal. This
/// is the static-prop test; a negative literal like `-1` is a unary expression, not a literal, so
/// it takes the (harmless, run-once) reactive path.
fn is_literal(expr: &Expr) -> bool {
    matches!(expr, Expr::Lit(_))
}

/// Lower an `if` chain to an `if`/`else` expression yielding a [`View`] on every path. A missing
/// `else` becomes an empty branch, so the expression always has a value — required since both
/// arms feed the enclosing `dynamic`.
fn expand_if(node: &IfNode) -> TokenStream2 {
    let cond = &node.cond;
    let then_view = child_list_to_view(&node.then_branch);
    let else_part = match &node.else_branch {
        None => {
            let empty = empty_view();
            quote! { { #empty } }
        }
        Some(ElseBranch::Block(children)) => {
            let view = child_list_to_view(children);
            quote! { { #view } }
        }
        Some(ElseBranch::If(inner)) => expand_if(inner),
    };
    quote! { if #cond { #then_view } else #else_part }
}

/// Lower a `match` to a `match` expression whose every arm yields a [`View`].
fn expand_match(node: &MatchNode) -> TokenStream2 {
    let scrutinee = &node.scrutinee;
    let arms = node.arms.iter().map(|arm| {
        let pat = &arm.pat;
        let guard = arm.guard.as_ref().map(|g| quote! { if #g });
        let body = child_list_to_view(&arm.body);
        quote! { #pat #guard => #body, }
    });
    quote! { match #scrutinee { #(#arms)* } }
}

/// Collapse a child list into a single [`View`]. Zero children is an empty fragment; otherwise a
/// fragment over the children, each coerced through `View::from`. A fragment adds no wrapper
/// node, so this costs no layout.
fn child_list_to_view(children: &[Node]) -> TokenStream2 {
    if children.is_empty() {
        empty_view()
    } else {
        let ui = ui_path();
        let views = children.iter().map(|child| {
            let expr = child.expand();
            quote! { #ui::View::from(#expr) }
        });
        quote! { #ui::fragment([ #(#views),* ]) }
    }
}

/// An empty fragment — a branch that renders nothing.
fn empty_view() -> TokenStream2 {
    let ui = ui_path();
    quote! { #ui::fragment(::std::vec::Vec::<#ui::View>::new()) }
}

/// Lower a text node. A string literal is a static [`text`] node; any other expression is a
/// reactive text hole updated in place, as plain text when it is `ToString` (an integer, a
/// `&str`) and as spans when it is a span list.
fn text_node(expr: &Expr) -> TokenStream2 {
    let ui = ui_path();
    if is_str_literal(expr) {
        return quote! { #ui::text(#expr) };
    }
    // Borrowed, as `ToString::to_string(&expr)` would, so a captured value is not moved out of
    // the `Fn` closure. The method resolves to the `ToString` or the span list trait by the
    // value's type; spanned on the value so a type that is neither is reported there.
    let content = quote_spanned! {expr.span()=>
        (&(#expr)).__tuidom_text_content()
    };
    quote! {
        #ui::__private::__dyn_text_content(move || {
            #[allow(unused_imports)]
            use #ui::__private::{TextFromSpans as _, TextFromString as _};
            #content
        })
    }
}

/// Lower a frames node. A list of string literals is static; any other list binds reactively,
/// as plain or span frames by its items' type (see [`text_node`]). The interval is a
/// `Duration`, never a literal, so it always binds.
fn frames_node(list: &Expr, interval: &Expr) -> TokenStream2 {
    let ui = ui_path();
    let frames = if is_str_literal_list(list) {
        quote! { #ui::frames(#list, ::std::time::Duration::ZERO) }
    } else {
        let content = quote_spanned! {list.span()=>
            (&(#list)).__tuidom_frames_content()
        };
        quote! {
            #ui::__private::__dyn_frames_content(
                move || {
                    #[allow(unused_imports)]
                    use #ui::__private::{FramesFromSpans as _, FramesFromStrings as _};
                    #content
                },
                ::std::time::Duration::ZERO,
            )
        }
    };
    quote! { #frames.dyn_interval(move || #interval) }
}

/// An array of string literals, or a reference to one.
fn is_str_literal_list(expr: &Expr) -> bool {
    match expr {
        Expr::Reference(reference) => is_str_literal_list(&reference.expr),
        Expr::Array(array) => array.elems.iter().all(is_str_literal),
        _ => false,
    }
}

impl Attr {
    fn expand(&self) -> TokenStream2 {
        let value = &self.value;
        let name = match &self.key {
            Key::Bare(name) => name,
            // A string literal value is static, anything else binds reactively and is
            // stringified through `Display`.
            Key::Quoted(key) => {
                return if is_str_literal(value) {
                    quote! { .attr(#key, #value) }
                } else {
                    quote! {
                        .dyn_attr(#key, move || ::std::string::ToString::to_string(&(#value)))
                    }
                };
            }
        };
        let key = name.to_string();
        match key.as_str() {
            // A `Style` is never a literal, so `style` is always a reactive whole-`Style` swap —
            // the engine animates the diff. A signal-free value (an inline `style!`) just runs
            // its effect once, which is the accepted cost of the literal-only static split.
            "style" => quote! { .dyn_style(move || #value) },
            "value" => {
                if is_str_literal(value) {
                    quote! { .value(#value) }
                } else {
                    quote! { .dyn_value(move || ::std::string::ToString::to_string(&(#value))) }
                }
            }
            "bind_value" => quote! { .bind_value(#value) },
            "buffer" => quote! { .dyn_buffer(move || #value) },
            "source" => quote! { .dyn_source(move || #value) },
            "fit" => quote! { .dyn_fit(move || #value) },
            "ref" => quote! { .node_ref(#value) },
            // Evaluated once as the element is built, so a signal read here is not tracked by the
            // element. Inside an `if`/`match`, it would subscribe the enclosing dynamic block.
            "transitions" => quote! { .transitions(#value) },
            // Evaluated once, like `transitions`: the trap opens at mount and closes on unmount.
            "trap_focus" => quote! { .trap_focus(#value) },
            "mask" => quote! { .dyn_mask(move || #value) },
            "focusable" | "tab_stop" | "disabled" | "multiline" => {
                if is_bool_literal(value) {
                    quote! { .#name(#value) }
                } else {
                    let setter = format_ident!("dyn_{}", key, span = name.span());
                    quote! { .#setter(move || #value) }
                }
            }
            "focus_style" | "active_style" | "disabled_style" => {
                let setter = format_ident!("dyn_{}", key, span = name.span());
                quote! { .#setter(move || #value) }
            }
            // `Element::check` leaves only events.
            _ => {
                let handler = event_handler(value);
                quote! { .#name(#handler) }
            }
        }
    }
}

/// Rebuild an event handler, wrapping a zero-argument closure (`|| …`) so it takes the ignored
/// event argument the engine listener requires (`|_| …`). Any other expression — a one-argument
/// closure, a function path — passes through untouched.
fn event_handler(value: &Expr) -> TokenStream2 {
    if let Expr::Closure(closure) = value
        && closure.inputs.is_empty()
    {
        let mut closure = closure.clone();
        closure.inputs.push(syn::Pat::Wild(syn::PatWild {
            attrs: Vec::new(),
            underscore_token: Default::default(),
        }));
        return quote! { #closure };
    }
    quote! { #value }
}

fn is_str_literal(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Lit(ExprLit {
            lit: Lit::Str(_),
            ..
        })
    )
}

fn is_bool_literal(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Lit(ExprLit {
            lit: Lit::Bool(_),
            ..
        })
    )
}

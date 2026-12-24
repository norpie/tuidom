//! The `# Props` section at the end of a props struct's docs. The builder has no page on
//! docs.rs, so this is where a library's props are documented.

use proc_macro2::{Delimiter, TokenStream as TokenStream2, TokenTree};
use quote::{ToTokens, quote};
use syn::{Attribute, Expr, ExprLit, Lit, Meta};

use crate::PropSpec;

/// The doc attributes listing `props`, to follow the component's own.
///
/// Each line starts with the space a `///` comment has, so rustdoc strips the same indentation
/// from these as from the component's docs.
pub(crate) fn props_section(props: &[PropSpec]) -> TokenStream2 {
    if props.is_empty() {
        return quote! {};
    }
    let entries = props.iter().map(entry);
    quote! {
        #[doc = ""]
        #[doc = " # Props"]
        #[doc = ""]
        #(#entries)*
    }
}

/// One list item: the prop's name, declared type and whether it is required, with its doc comment
/// as the item's further paragraphs.
fn entry(prop: &PropSpec) -> TokenStream2 {
    let kind = if prop.default.is_none() {
        "required"
    } else {
        "optional"
    };
    let summary = format!(
        " - `{}`: `{}`, {kind}",
        prop.name,
        type_string(&prop.declared)
    );
    let mut lines = vec![quote! { #summary }];
    let docs: Vec<&Expr> = prop.docs.iter().filter_map(doc_value).collect();
    if !docs.is_empty() {
        lines.push(quote! { "" });
        lines.extend(docs.into_iter().map(indented));
        lines.push(quote! { "" });
    }
    match prop.cfg_predicate() {
        Some(cfg) => quote! { #(#[cfg_attr(#cfg, doc = #lines)])* },
        None => quote! { #(#[doc = #lines])* },
    }
}

/// The text of a doc comment; `#[doc(hidden)]` and the like have none.
fn doc_value(attr: &Attribute) -> Option<&Expr> {
    match &attr.meta {
        Meta::NameValue(meta) => Some(&meta.value),
        _ => None,
    }
}

/// A doc comment's lines, indented to stay inside the list item.
fn indented(doc: &Expr) -> TokenStream2 {
    match doc {
        Expr::Lit(ExprLit {
            lit: Lit::Str(text),
            ..
        }) => {
            let text = text
                .value()
                .split('\n')
                .map(|line| format!("  {line}"))
                .collect::<Vec<_>>()
                .join("\n");
            quote! { #text }
        }
        // `#[doc = include_str!(..)]` and other macros, which only the compiler can expand.
        other => quote! { ::core::concat!("   ", #other) },
    }
}

/// A type as it would be written, without the spaces a token stream puts between every token.
fn type_string(ty: &impl ToTokens) -> String {
    let mut out = String::new();
    write_tokens(&mut out, ty.to_token_stream());
    out
}

fn write_tokens(out: &mut String, tokens: TokenStream2) {
    // Whether a following word needs a space to stay apart from what was written last.
    let mut after_word = false;
    let mut tokens = tokens.into_iter().peekable();
    while let Some(token) = tokens.next() {
        match token {
            TokenTree::Ident(word) => {
                if after_word {
                    out.push(' ');
                }
                out.push_str(&word.to_string());
                after_word = true;
            }
            TokenTree::Literal(literal) => {
                if after_word {
                    out.push(' ');
                }
                out.push_str(&literal.to_string());
                after_word = true;
            }
            TokenTree::Group(group) => {
                let (open, close) = match group.delimiter() {
                    Delimiter::Parenthesis => ("(", ")"),
                    Delimiter::Bracket => ("[", "]"),
                    Delimiter::Brace => ("{", "}"),
                    Delimiter::None => ("", ""),
                };
                out.push_str(open);
                write_tokens(out, group.stream());
                trim_end(out);
                out.push_str(close);
                after_word = group.delimiter() != Delimiter::Bracket;
            }
            TokenTree::Punct(punct) => {
                let mut next_is = |c: char| {
                    tokens
                        .next_if(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == c))
                        .is_some()
                };
                after_word = false;
                match punct.as_char() {
                    // A lifetime's quote: `&'a str`, but `dyn Any + 'a`.
                    '\'' => out.push('\''),
                    ',' => out.push_str(", "),
                    ';' => out.push_str("; "),
                    ':' if next_is(':') => out.push_str("::"),
                    ':' => out.push_str(": "),
                    '-' if next_is('>') => {
                        trim_end(out);
                        out.push_str(" -> ");
                    }
                    c @ ('+' | '=') => {
                        trim_end(out);
                        out.extend([' ', c, ' ']);
                    }
                    '>' => {
                        trim_end(out);
                        out.push('>');
                        after_word = true;
                    }
                    c => out.push(c),
                }
            }
        }
    }
}

fn trim_end(out: &mut String) {
    out.truncate(out.trim_end().len());
}

#[cfg(test)]
mod tests {
    use syn::{Item, ItemFn, parse_quote};

    use super::*;
    use crate::expand_component;

    fn printed(ty: syn::Type) -> String {
        type_string(&ty)
    }

    #[test]
    fn types_print_as_they_are_written() {
        for (ty, expected) in [
            (printed(parse_quote!(i32)), "i32"),
            (printed(parse_quote!(&'static str)), "&'static str"),
            (
                printed(parse_quote!(Vec<(String, u8)>)),
                "Vec<(String, u8)>",
            ),
            (printed(parse_quote!([u8; 4])), "[u8; 4]"),
            (
                printed(parse_quote!(::std::path::PathBuf)),
                "::std::path::PathBuf",
            ),
            (
                printed(parse_quote!(Callback<usize, View>)),
                "Callback<usize, View>",
            ),
            (
                printed(parse_quote!(
                    Option<Arc<dyn Fn(&mut T) -> Vec<u8> + Send + 'static>>
                )),
                "Option<Arc<dyn Fn(&mut T) -> Vec<u8> + Send + 'static>>",
            ),
            (
                printed(parse_quote!(Box<dyn Iterator<Item = u8>>)),
                "Box<dyn Iterator<Item = u8>>",
            ),
            (
                printed(parse_quote!(for<'a> fn(&'a str) -> &'a str)),
                "for<'a> fn(&'a str) -> &'a str",
            ),
            (
                printed(parse_quote!(<T as Trait>::Output)),
                "<T as Trait>::Output",
            ),
        ] {
            assert_eq!(ty, expected);
        }
    }

    /// The struct's doc attributes, `cfg_attr` ones written out with their condition.
    fn struct_docs(func: ItemFn) -> Vec<String> {
        let file: syn::File = syn::parse2(expand_component(func, false).unwrap()).unwrap();
        let Some(Item::Struct(props)) = file.items.first() else {
            panic!("the expansion starts with the props struct");
        };
        props
            .attrs
            .iter()
            .filter_map(|attr| match &attr.meta {
                Meta::NameValue(meta) if meta.path.is_ident("doc") => match &meta.value {
                    Expr::Lit(ExprLit {
                        lit: Lit::Str(text),
                        ..
                    }) => Some(text.value()),
                    _ => None,
                },
                Meta::List(list) if list.path.is_ident("cfg_attr") => Some(list.tokens.to_string()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_documented_component_lists_its_props() {
        let docs = struct_docs(parse_quote! {
            /// A card.
            fn Card(
                /// Shown at the top.
                title: String,
                footer: Option<&'static str>,
                #[cfg(feature = "x")] extra: u8,
            ) -> View {
                view! {}
            }
        });
        assert_eq!(
            docs,
            [
                " A card.",
                "",
                " # Props",
                "",
                " - `title`: `String`, required",
                "",
                "   Shown at the top.",
                "",
                " - `footer`: `Option<&'static str>`, optional",
                "feature = \"x\" , doc = \" - `extra`: `u8`, required\"",
            ]
        );
    }

    #[test]
    fn an_undocumented_component_stays_undocumented() {
        let docs = struct_docs(parse_quote! {
            fn Card(title: String) -> View {
                view! {}
            }
        });
        assert!(docs.is_empty());
    }
}

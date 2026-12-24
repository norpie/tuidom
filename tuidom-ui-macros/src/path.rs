//! The path generated code names `tuidom-ui` by, which is whatever the calling crate's manifest
//! calls its dependency on it.

use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::{Ident, Span, TokenStream};
use quote::quote_spanned;

pub(crate) fn ui_path() -> TokenStream {
    ui_path_at(Span::call_site())
}

/// [`ui_path`] with every token at `span`, for errors about the path to be reported there.
pub(crate) fn ui_path_at(span: Span) -> TokenStream {
    // `Itself` covers the crate's own tests and examples too, where only `::tuidom_ui` resolves.
    let name = match crate_name("tuidom-ui") {
        Ok(FoundCrate::Name(name)) => name,
        Ok(FoundCrate::Itself) | Err(_) => "tuidom_ui".to_string(),
    };
    let name = Ident::new(&name, span);
    quote_spanned!(span=> ::#name)
}

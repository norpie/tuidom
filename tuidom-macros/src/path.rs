//! The path generated code names the engine by: the calling crate's own dependency on `tuidom`,
//! or the one `tuidom-ui` re-exports when it has only that.

use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::{Ident, Span, TokenStream};
use quote::quote;

pub(crate) fn engine_path() -> TokenStream {
    match crate_name("tuidom") {
        Ok(FoundCrate::Name(name)) => {
            let name = Ident::new(&name, Span::call_site());
            quote!(::#name)
        }
        Ok(FoundCrate::Itself) => quote!(::tuidom),
        Err(_) => match crate_name("tuidom-ui") {
            Ok(FoundCrate::Name(name)) => {
                let name = Ident::new(&name, Span::call_site());
                quote!(::#name::tuidom)
            }
            _ => quote!(::tuidom),
        },
    }
}

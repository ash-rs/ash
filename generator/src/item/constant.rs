use std::fmt::Display;

use super::{Code, Context};
use crate::output::{CodeMap, GlobExport, OutputLocation};
use analysis::{
    item::constant::{Constant, ConstantType},
    name::ConstantName,
    rust::RustTokens,
    xml::cexpr::CExprItem,
};
use proc_macro2::TokenStream;
use quote::quote;
use tracing::{instrument, trace};

pub(super) fn ty(ctx: &Context, constant: &Constant) -> TokenStream {
    match constant.ty {
        ConstantType::Integer(primary_ty) => ctx.primary_type_tokens(primary_ty),
        ConstantType::String => quote! { &CStr },
    }
}

pub(super) fn ref_page_doc_comment(name: ConstantName, description: impl Display) -> String {
    let target = match name.get_extension_special() {
        Some(_) => "",
        None => name.original(),
    };

    crate::ref_page_doc_comment(target, description)
}

impl Code for Constant {
    #[instrument(skip(ctx, codemap))]
    fn code(&self, ctx: &Context, codemap: &mut CodeMap) {
        trace!("generating");

        let output = OutputLocation::primary_of(self.required_by, GlobExport::Yes);
        let octx = codemap.octx(output, ctx);
        let doc = ref_page_doc_comment(self.name, "Constant");
        let doc_alias = self.name.original();
        let mut name = octx.constant_token(self.name);

        if let Some(special) = self.name.get_extension_special() {
            let new_name = octx.constant_token_from_prefix_stripped(special);
            octx.output().glob_export = GlobExport::No;
            octx.emit_reexport(new_name.clone(), name);
            name = new_name;
        }

        let ty = ty(ctx, self);
        let value = CExprItem::tokens(self.value.iter(), &*octx);
        octx.emit_tokens(quote! {
            #[doc = #doc]
            #[doc(alias = #doc_alias)]
            pub const #name: #ty = #value;
        });
    }
}

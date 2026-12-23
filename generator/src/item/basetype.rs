use super::{Code, Context};
use crate::output::{CodeMap, GlobExport, OutputLocation};
use analysis::{
    item::basetype::BaseType,
    rust::{Lifetime, RustTokens},
};
use quote::quote;
use tracing::{instrument, trace};

impl Code for BaseType {
    #[instrument(skip(ctx, codemap))]
    fn code(&self, ctx: &Context, codemap: &mut CodeMap) {
        trace!("generating");
        let output = OutputLocation::primary_of(self.required_by, GlobExport::Yes);
        let octx = codemap.octx(output, ctx);
        let doc = crate::ref_page_doc_comment(self.name.original(), "Basetype");
        let doc_alias = self.name.original();
        let name = octx.type_tokens(self.name, false, Lifetime::PLACEHOLDER);
        let ty = self.ty.to_rust(Lifetime::PLACEHOLDER).tokens(&*octx);

        octx.emit_tokens(quote! {
            #[doc = #doc]
            #[doc(alias = #doc_alias)]
            pub type #name = #ty;
        });
    }
}

use super::{Code, Context};
use crate::{
    CodeMap,
    output::{GlobExport, OutputLocation},
};
use analysis::{
    item::{
        ConstantItem,
        alias::{CommandAlias, ConstantAlias, TypeAlias},
    },
    rust::{Lifetime, RustTokens},
};
use quote::quote;
use tracing::{instrument, trace};

impl Code for TypeAlias {
    #[instrument(skip(ctx, codemap))]
    fn code(&self, ctx: &Context, codemap: &mut CodeMap) {
        trace!("generating");
        let output = OutputLocation::primary_of(self.required_by, GlobExport::Yes);
        let octx = codemap.octx(output, ctx);
        let lifetime = Lifetime("a");
        let doc = crate::ref_page_doc_comment(self.name.original(), "Type alias");
        let doc_alias = self.name.original();
        let name = octx.type_tokens(self.name, false, lifetime);
        let target = octx.type_tokens(self.target, true, lifetime);

        octx.emit_tokens(quote! {
            #[doc = #doc]
            #[doc(alias = #doc_alias)]
            pub type #name = #target;
        });
    }
}

impl Code for CommandAlias {
    #[instrument(skip(ctx, codemap))]
    fn code(&self, ctx: &Context, codemap: &mut CodeMap) {
        trace!("generating");
        let output = OutputLocation::primary_of(self.required_by, GlobExport::Yes);
        let octx = codemap.octx(output, ctx);
        let doc = crate::ref_page_doc_comment(self.name.original(), "Command alias");
        let name = octx.command_tokens(self.name, false);
        let target = octx.command_tokens(self.target, true);

        octx.emit_tokens(quote! {
            #[doc = #doc]
            pub type #name = #target;
        });
    }
}

impl Code for ConstantAlias {
    #[instrument(skip(ctx, codemap))]
    fn code(&self, ctx: &Context, codemap: &mut CodeMap) {
        trace!("generating");
        let output = OutputLocation::primary_of(self.required_by, GlobExport::Yes);
        let octx = codemap.octx(output, ctx);

        let doc = crate::item::constant::ref_page_doc_comment(self.name, "Constant alias");
        let name = octx.constant_token(self.name);

        let ConstantItem::Constant(target) = &octx.items.constants[&self.target] else {
            panic!();
        };

        let ty = crate::item::constant::ty(ctx, target);
        let target_tokens = octx.constant_tokens(self.target, true);

        octx.emit_tokens(quote! {
            #[doc = #doc]
            pub const #name: #ty = #target_tokens;
        });
    }
}

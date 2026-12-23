use super::{Code, Context};
use crate::output::{CodeMap, GlobExport, OutputLocation};
use analysis::{
    decl::Ty,
    item::function::{Command, FuncPointer},
    rust::{Lifetime, RustTokens, RustTy},
};
use heck::ToSnekCase;
use quote::quote;
use tracing::{instrument, trace};

impl Code for FuncPointer {
    #[instrument(skip(ctx, codemap))]
    fn code(&self, ctx: &Context, codemap: &mut CodeMap) {
        trace!("generating");
        let output = OutputLocation::primary_of(self.required_by, GlobExport::Yes);
        let octx = codemap.octx(output, ctx);

        let doc = crate::ref_page_doc_comment(self.name.original(), "Function pointer type");

        let name = octx.func_pointer_tokens(self.name, false);
        let params = self.params.iter().map(|param| match param.decl.ty {
            Ty::Ptr(pointee @ Ty::ApiType(_), mutability) => {
                let name = crate::escape_ident(
                    &crate::strip_leading_p(param.decl.name.original()).to_snek_case(),
                );
                let ty = RustTy::Ref(
                    Box::new(pointee.to_rust(Lifetime::PLACEHOLDER)),
                    Lifetime::PLACEHOLDER,
                    mutability,
                )
                .tokens(&*octx);
                let ty = if param.optional_at_depth(0) == Some(true) {
                    quote!(Option<#ty>)
                } else {
                    ty
                };
                quote! { #name: #ty }
            }
            _ => param.decl.to_rust(Lifetime::PLACEHOLDER).tokens(&*octx),
        });
        let ret = self.return_type.as_ref().map(|ty| {
            let rust_ty = ty.to_rust(Lifetime::PLACEHOLDER).tokens(&*octx);
            quote! { -> #rust_ty }
        });

        octx.emit_tokens(quote! {
            #[doc = #doc]
            pub type #name = Option<unsafe extern "system" fn(#( #params ),*) #ret>;
        });
    }
}

impl Code for Command {
    #[instrument(skip(ctx, codemap))]
    fn code(&self, ctx: &Context, codemap: &mut CodeMap) {
        trace!("generating");
        let output = OutputLocation::primary_of(self.required_by, GlobExport::Yes);
        let octx = codemap.octx(output, ctx);

        let doc = crate::ref_page_doc_comment(self.name.original(), "Command type");
        let name = octx.command_tokens(self.name, false);
        let params = self
            .params
            .values()
            .map(|param| param.decl.to_rust(Lifetime::PLACEHOLDER).tokens(&*octx));
        let ret = self.return_type.as_ref().map(|ty| {
            let rust_ty = ty.to_rust(Lifetime::PLACEHOLDER).tokens(&*octx);
            quote! { -> #rust_ty }
        });

        octx.emit_tokens(quote! {
            #[doc = #doc]
            pub type #name = unsafe extern "system" fn(#( #params ),*) #ret;
        });
    }
}

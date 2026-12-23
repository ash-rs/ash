use crate::{
    decl::{ArrayLen, CPrimaryType, Decl, Mutability, Ty},
    name::{
        CMacroName, CommandName, ConstantName, EnumeratorName, FuncPointerName, PlatformTypeName,
        TypeName, VariableName,
    },
    xml::cexpr::CExprItem,
};
use proc_macro2::{Literal, Punct, Spacing, TokenStream};
use quote::{ToTokens, TokenStreamExt};
use quote::{format_ident, quote};
use std::{borrow::Borrow, mem};
use syn::Ident;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lifetime(pub &'static str);

impl Lifetime {
    pub const PLACEHOLDER: Lifetime = Lifetime("_");
    pub const STATIC: Lifetime = Lifetime("static");
}

impl ToTokens for Lifetime {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.append(Punct::new('\'', Spacing::Joint));
        format_ident!("{}", self.0).to_tokens(tokens);
    }
}

#[derive(Debug)]
pub struct RustDecl {
    pub name: VariableName,
    pub ty: RustTy,
}

impl Decl {
    pub fn to_rust(&self, lifetime: Lifetime) -> RustDecl {
        RustDecl {
            name: self.name,
            ty: self.ty.to_rust(lifetime),
        }
    }
}

#[derive(Debug, Clone)]
pub enum RustTy {
    Bind(Ty, Lifetime),
    Ref(Box<RustTy>, Lifetime, Mutability),
    ArrayRef(Box<RustTy>, Lifetime, Mutability, Option<ArrayLen>),
    Tokens(TokenStream),
    WithGenerics {
        tokens: TokenStream,
        generic_args: Vec<RustTy>,
    },
}

impl Ty {
    pub fn to_rust(&self, lifetime: Lifetime) -> RustTy {
        RustTy::Bind(self.clone(), lifetime)
    }
}

pub trait RustTokens {
    fn variable_token(&self, name: VariableName) -> Ident;

    fn type_tokens(&self, name: TypeName, qualified: bool, lifetime: Lifetime) -> TokenStream;

    fn func_pointer_tokens(&self, name: FuncPointerName, qualified: bool) -> TokenStream;

    fn command_tokens(&self, name: CommandName, qualified: bool) -> TokenStream;

    fn constant_tokens(&self, name: ConstantName, qualified: bool) -> TokenStream;

    fn enumerator_tokens(
        &self,
        name: EnumeratorName,
        type_name: TypeName,
        qualified: bool,
    ) -> TokenStream;

    fn cmacro_tokens(&self, name: CMacroName, qualified: bool) -> TokenStream;

    fn platform_type_tokens(&self, name: PlatformTypeName, qualified: bool) -> TokenStream;

    fn primary_type_tokens(&self, primary_ty: CPrimaryType) -> TokenStream {
        match primary_ty {
            CPrimaryType::Void => quote! { ffi::c_void },
            CPrimaryType::Char => quote! { ffi::c_char },
            CPrimaryType::Int => quote! { ffi::c_int },
            CPrimaryType::UnsignedLong => quote! { ffi::c_ulong },
            CPrimaryType::Float => quote! { ffi::c_float },
            CPrimaryType::Double => quote! { ffi::c_double },
            CPrimaryType::Int8 => quote! { i8 },
            CPrimaryType::UInt8 => quote! { u8 },
            CPrimaryType::Int16 => quote! { i16 },
            CPrimaryType::UInt16 => quote! { u16 },
            CPrimaryType::Int32 => quote! { i32 },
            CPrimaryType::UInt32 => quote! { u32 },
            CPrimaryType::Int64 => quote! { i64 },
            CPrimaryType::UInt64 => quote! { u64 },
            CPrimaryType::Size => quote! { usize },
            CPrimaryType::SSize => quote! { isize },
        }
    }
}

impl RustDecl {
    /// Gives you this declaration in the form of `#name: #ty`.
    pub fn tokens(&self, ctx: &impl RustTokens) -> TokenStream {
        let name = ctx.variable_token(self.name);
        let ty = self.ty.tokens(ctx);
        quote! { #name: #ty }
    }
}

impl ArrayLen {
    pub fn tokens(&self, ctx: &impl RustTokens) -> TokenStream {
        match self {
            ArrayLen::Constant(constant_name) => ctx.constant_tokens(*constant_name, true),
            ArrayLen::Literal(value) => {
                let literal = Literal::u128_unsuffixed(*value);
                quote::quote! { #literal }
            }
        }
    }
}

impl RustTy {
    pub fn tokens(&self, toks: &impl RustTokens) -> TokenStream {
        match self {
            RustTy::Bind(ty, lifetime) => match ty {
                Ty::ApiType(name) => toks.type_tokens(*name, true, *lifetime),
                Ty::ApiFuncPointer(name) => toks.func_pointer_tokens(*name, true),
                Ty::CPrimary(base_ty) => toks.primary_type_tokens(*base_ty),
                Ty::Platform(name) => toks.platform_type_tokens(*name, true),
                Ty::Ptr(ty, mutability) => {
                    let mutability = match mutability {
                        Mutability::Not => quote! { const },
                        Mutability::Mut => quote! { mut },
                    };

                    let ty = ty.to_rust(*lifetime).tokens(toks);
                    quote! { * #mutability #ty }
                }
                Ty::Array(ty, array_len) => {
                    let ty = ty.to_rust(*lifetime).tokens(toks);
                    let array_len = array_len.tokens(toks);
                    quote! { [#ty; #array_len as _] }
                }
            },
            RustTy::Ref(ty, lifetime, mutability) => {
                let mutability = match mutability {
                    Mutability::Not => quote! {},
                    Mutability::Mut => quote! { mut },
                };

                let ty = ty.tokens(toks);
                if *lifetime == Lifetime::PLACEHOLDER {
                    quote! { &#mutability #ty }
                } else {
                    quote! { &#lifetime #mutability #ty }
                }
            }
            RustTy::ArrayRef(ty, lifetime, mutability, len) => {
                let mutability = match mutability {
                    Mutability::Not => quote! {},
                    Mutability::Mut => quote! { mut },
                };
                let len = len.as_ref().map(|len| {
                    let len = len.tokens(toks);
                    quote! { ; #len}
                });
                let ty = ty.tokens(toks);
                if *lifetime == Lifetime::PLACEHOLDER {
                    quote! { &#mutability [#ty #len] }
                } else {
                    quote! { &#lifetime #mutability [#ty #len] }
                }
            }
            RustTy::Tokens(tokens) => tokens.clone(),
            RustTy::WithGenerics {
                tokens,
                generic_args,
            } => {
                let generic_args = (!generic_args.is_empty()).then(|| {
                    let arg_tokens = generic_args.iter().map(|arg| arg.tokens(toks));
                    quote! { <#(#arg_tokens),*> }
                });

                quote! { #tokens #generic_args }
            }
        }
    }
}

impl CExprItem {
    pub fn tokens(
        items: impl Iterator<Item = impl Borrow<CExprItem>>,
        toks: &impl RustTokens,
    ) -> TokenStream {
        let mut output = TokenStream::new();
        let mut tmp_s = String::new();
        fn move_into_tokens(ts: &mut TokenStream, s: &mut String) {
            ts.extend::<TokenStream>(mem::take(s).parse().unwrap())
        }

        for item in items {
            match item.borrow() {
                CExprItem::Punct('~') => tmp_s.push('!'),
                CExprItem::Punct(c) => tmp_s.push(*c),
                CExprItem::NumericLiteral(lit) => tmp_s.push_str(lit),
                CExprItem::U32ArgVar(name) => tmp_s.push_str(name),
                CExprItem::StringLiteral(content) => tmp_s.push_str(&format!("c\"{content}\"")),
                CExprItem::MacroCall { macro_name, args } => {
                    move_into_tokens(&mut output, &mut tmp_s);
                    let name = toks.cmacro_tokens(*macro_name, true);

                    output.extend(if args.is_empty() {
                        quote! { #name }
                    } else {
                        let args = args.iter().map(|arg| CExprItem::tokens(arg.iter(), toks));
                        quote! { #name( #(#args),* ) }
                    });
                }
            }
        }

        move_into_tokens(&mut output, &mut tmp_s);
        output
    }
}

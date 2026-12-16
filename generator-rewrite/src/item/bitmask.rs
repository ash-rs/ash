use super::{Code, Context};
use crate::output::{CodeMap, GlobExport, OutputLocation};
use analysis::{
    item::bitmask::{BitMask, BitWidth, Item, Value},
    rust::RustTokens,
    xml::{Deprecated, cexpr::CExprItem},
};
use proc_macro2::{Literal, TokenStream};
use quote::quote;
use tracing::{instrument, trace};

impl Code for BitMask {
    #[instrument(skip(ctx, codemap))]
    fn code(&self, ctx: &Context, codemap: &mut CodeMap) {
        trace!("generating");
        let output = OutputLocation::primary_of(self.required_by, GlobExport::Yes);
        let octx = codemap.octx(output, ctx);
        let name_tokens = octx.type_tokens(self.bitmask_name, false, None);
        let base_ty = match self.bitwidth {
            BitWidth::Bits32 => quote! { u32 },
            BitWidth::Bits64 => quote! { u64 },
        };

        let mut bits_doc_link = None;
        let mut bits_definition = TokenStream::default();
        let mut bitmask_impl_map = CodeMap::default();
        let mut bits_impl_map = CodeMap::default();
        let mut debug_items = Vec::new();
        let mut any_deprecated = false;
        if let Some(bits_name) = self.bits_name {
            let bits_name_tokens = octx.type_tokens(bits_name, false, None);
            bits_doc_link = Some(format!("[`{bits_name_tokens}`]"));

            let doc = crate::ref_page_doc_comment(
                bits_name.original(),
                format!("Bits enum of [`{name_tokens}`]"),
            );
            bits_definition = quote! {
                #[doc = #doc]
                #[repr(transparent)]
                #[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
                pub struct #bits_name_tokens(pub(crate) #base_ty);

                impl #bits_name_tokens {
                    ///Converts this enum variant to the corresponding bitmask
                    #[inline]
                    pub const fn bitmask(&self) -> #name_tokens {
                        #name_tokens::from_raw(self.0)
                    }

                    #[inline]
                    pub const fn from_raw(x: #base_ty) -> Self {
                        Self(x)
                    }

                    #[inline]
                    pub const fn as_raw(self) -> #base_ty {
                        self.0
                    }
                }

                #[cfg(feature = "debug")]
                impl fmtd::Debug for #bits_name_tokens {
                    fn fmt(&self, f: &mut fmtd::Formatter) -> fmtd::Result {
                        fmtd::Debug::fmt(&self.bitmask(), f)
                    }
                }
            };

            for (&name, item) in &self.items {
                let Item {
                    required_by,
                    value,
                    // `Deprecated::Aliased` enums have degenerated names
                    deprecated: deprecated @ (None | Some(Deprecated::True)),
                } = item
                else {
                    continue;
                };

                let deprecated_attr = deprecated.map(|_| {
                    any_deprecated = true;
                    quote! { #[deprecated] }
                });
                let allow_deprecated = deprecated.map(|_| quote! { #[allow(deprecated)] });

                let name = octx.enumerator_tokens(name, bits_name, false);
                let output = OutputLocation::primary_of(*required_by, GlobExport::No);
                let value_tokens = match &value {
                    Value::BitPos(bitpos) => {
                        let literal = Literal::u8_unsuffixed(*bitpos);
                        quote! { Self(1 << #literal) }
                    }
                    Value::Expr(cexpr_items) => {
                        let expr = CExprItem::tokens(cexpr_items.iter(), &*octx);
                        quote! { Self(#expr) }
                    }
                    Value::Alias(enumerator_name) => {
                        let en = octx.enumerator_tokens(*enumerator_name, bits_name, false);
                        quote! { Self::#en }
                    }
                };

                bits_impl_map.octx(output, ctx).emit_tokens(quote! {
                    #deprecated_attr
                    pub const #name: Self = #value_tokens;
                });

                let bits_path = octx.type_tokens(
                    bits_name,
                    output.require != self.required_by.primary_location(),
                    None,
                );

                // Reads the deprecated constant of the bits, hence the allowance.
                bitmask_impl_map.octx(output, ctx).emit_tokens(quote! {
                    #deprecated_attr
                    #allow_deprecated
                    pub const #name: Self = Self(#bits_path::#name.0);
                });

                if !matches!(value, Value::Alias(..)) {
                    let is_provisional = required_by.primary_location().is_provisional(ctx);
                    let provisional_guard =
                        is_provisional.then_some(quote! { #[cfg(feature = "provisional")] });

                    let name_string = name.to_string();
                    debug_items.push(quote! {
                        #provisional_guard
                        (Self::#name.0, #name_string)
                    });
                }
            }
        }

        let debug_content = match debug_items.as_slice() {
            [] => quote! { fmtd::Debug::fmt(&self.0, f) },
            debug_items => quote! { crate::debug_flags(f, &[ #( #debug_items, )* ], self.0) },
        };
        // The debug items name the deprecated constants.
        let allow_deprecated = any_deprecated.then_some(quote! { #[allow(deprecated)] });

        let doc = crate::ref_page_doc_comment(
            self.bitmask_name.original(),
            match bits_doc_link {
                Some(bits_doc_link) => format!("Bitmask of {bits_doc_link}",),
                None => "Bitmask".into(),
            },
        );
        octx.emit_tokens(quote! {
            #[doc = #doc]
            #[repr(transparent)]
            #[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
            pub struct #name_tokens(pub(crate) #base_ty);

            #[cfg(feature = "debug")]
            #allow_deprecated
            impl fmtd::Debug for #name_tokens {
                fn fmt(&self, f: &mut fmtd::Formatter) -> fmtd::Result {
                    #debug_content
                }
            }

            impl #name_tokens {
                pub const fn empty() -> Self {
                    Self(0)
                }

                pub const fn from_raw(x: #base_ty) -> Self {
                    Self(x)
                }

                pub const fn as_raw(self) -> #base_ty {
                    self.0
                }

                pub const fn is_empty(self) -> bool {
                    self.0 == Self::empty().0
                }

                pub const fn intersects(self, other: Self) -> bool {
                    !Self(self.0 & other.0).is_empty()
                }

                pub const fn contains(self, other: Self) -> bool {
                    self.0 & other.0 == other.0
                }
            }

            impl BitOr for #name_tokens {
                type Output = Self;

                fn bitor(self, rhs: Self) -> Self {
                    Self(self.0 | rhs.0)
                }
            }

            impl BitOrAssign for #name_tokens {
                fn bitor_assign(&mut self, rhs: Self) {
                    *self = *self | rhs;
                }
            }

            impl BitAnd for #name_tokens {
                type Output = Self;

                fn bitand(self, rhs: Self) -> Self {
                    Self(self.0 & rhs.0)
                }
            }

            impl BitAndAssign for #name_tokens {
                fn bitand_assign(&mut self, rhs: Self) {
                    *self = *self & rhs;
                }
            }

            impl BitXor for #name_tokens {
                type Output = Self;

                fn bitxor(self, rhs: Self) -> Self {
                    Self(self.0 ^ rhs.0)
                }
            }

            impl BitXorAssign for #name_tokens {
                fn bitxor_assign(&mut self, rhs: Self) {
                    *self = *self ^ rhs;
                }
            }

            impl Not for #name_tokens {
                type Output = Self;

                fn not(self) -> Self {
                    Self(!self.0)
                }
            }

            #bits_definition
        });

        if let Some(bits_name) = self.bits_name {
            for (type_name, impl_map) in [
                (self.bitmask_name, bitmask_impl_map),
                (bits_name, bits_impl_map),
            ] {
                codemap.extend_mapped(impl_map, ctx, |octx, impl_tokens| {
                    let qualified = octx.output().require != self.required_by.primary_location();
                    let bits_path = octx.type_tokens(type_name, qualified, None);

                    let doc = octx.output().provided_by_doc_comment();
                    quote! {
                        #[doc = #doc]
                        impl #bits_path { #impl_tokens }
                    }
                });
            }
        }
    }
}

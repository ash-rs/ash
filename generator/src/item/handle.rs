use super::{Code, Context};
use crate::output::{CodeMap, GlobExport, OutputLocation};
use analysis::{
    item::handle::Handle,
    name::TypeName,
    rust::{Lifetime, RustTokens},
};
use quote::quote;
use tracing::{instrument, trace};

impl Code for Handle {
    #[instrument(skip(ctx, codemap))]
    fn code(&self, ctx: &Context, codemap: &mut CodeMap) {
        trace!("generating");
        let output = OutputLocation::primary_of(self.required_by, GlobExport::Yes);
        let octx = codemap.octx(output, ctx);
        let doc_alias = self.name.original();
        let name = octx.type_tokens(self.name, false, Lifetime::PLACEHOLDER);
        let ty = octx.enumerator_tokens(self.object_type, TypeName::VK_OBJECT_TYPE, true);

        let code = if self.dispatchable {
            let doc = crate::ref_page_doc_comment(self.name.original(), "Dispatchable handle");
            quote! {
                #[doc = #doc]
                #[doc(alias = #doc_alias)]
                #[repr(transparent)]
                #[derive(Eq, PartialEq, Ord, PartialOrd, Clone, Copy, Hash)]
                pub struct #name(*mut ffi::c_void);

                impl Default for #name {
                    fn default() -> Self {
                        Self::null()
                    }
                }

                impl Handle for #name {
                    const TYPE: vk::ObjectType = #ty;

                    fn as_raw(self) -> u64 {
                        self.0 as u64
                    }

                    fn from_raw(x: u64) -> Self {
                        Self(x as _)
                    }
                }

                unsafe impl Send for #name {}
                unsafe impl Sync for #name {}

                impl #name {
                    pub const fn null() -> Self {
                        Self(ptr::null_mut())
                    }

                    pub const fn from_ptr(ptr: *mut ffi::c_void) -> Self {
                        Self(ptr)
                    }

                    pub const fn as_ptr(self) -> *mut ffi::c_void {
                        self.0
                    }
                }

                impl fmt::Pointer for #name {
                    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                        fmt::Pointer::fmt(&self.0, f)
                    }
                }

                #[cfg(feature = "debug")]
                impl fmtd::Debug for #name {
                    fn fmt(&self, f: &mut fmtd::Formatter) -> fmtd::Result {
                        fmtd::Debug::fmt(&self.0, f)
                    }
                }
            }
        } else {
            let doc = crate::ref_page_doc_comment(self.name.original(), "Non-dispatchable handle");
            quote! {
                #[doc = #doc]
                #[doc(alias = #doc_alias)]
                #[repr(transparent)]
                #[derive(Eq, PartialEq, Ord, PartialOrd, Clone, Copy, Hash, Default)]
                pub struct #name(u64);

                impl Handle for #name {
                    const TYPE: vk::ObjectType = #ty;

                    fn as_raw(self) -> u64 {
                        self.0
                    }

                    fn from_raw(x: u64) -> Self {
                        Self(x)
                    }
                }

                impl #name {
                    pub const fn null() -> Self {
                        Self(0)
                    }
                }

                impl fmt::Pointer for #name {
                    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                        write!(f, "0x{:x}", self.0)
                    }
                }

                #[cfg(feature = "debug")]
                impl fmtd::Debug for #name {
                    fn fmt(&self, f: &mut fmtd::Formatter) -> fmtd::Result {
                        write!(f, "0x{:x}", self.0)
                    }
                }
            }
        };

        octx.emit_tokens(code)
    }
}

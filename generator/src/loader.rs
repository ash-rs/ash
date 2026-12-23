use crate::{
    Context, Function, Safety,
    output::{CodeMap, GlobExport, OutputContext, OutputLocation},
};
use analysis::{
    decl::{CPrimaryType, Mutability, Ty},
    item::{
        CommandItem, RequireLocation, TypeItem,
        function::{Command, CommandParam, Length},
    },
    name::{CommandName, TypeName, VariableName},
    rust::{Lifetime, RustTokens, RustTy},
};
use anyhow::{Result, anyhow};
use heck::ToSnekCase;
use indexmap::IndexMap;
use proc_macro2::{Literal, TokenStream};
use quote::{format_ident, quote};
use std::{ffi::CString, iter, ptr};
use syn::Ident;
use tracing::{debug, error, trace};

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub enum FunctionType {
    Static,
    Entry,
    Instance,
    Device,
}

impl FunctionType {
    fn of_command(ctx: &Context, command: &Command) -> FunctionType {
        if command.name == CommandName::VK_GET_INSTANCE_PROC_ADDR {
            return FunctionType::Static;
        } else if command.name == CommandName::VK_GET_DEVICE_PROC_ADDR {
            return FunctionType::Instance;
        }

        let (_name, first_param) = command.params.first().expect("cmds should have params");
        if let Ty::ApiType(type_name) = first_param.decl.ty
            && let TypeItem::Handle(handle) = ctx.resolve_type(type_name)
        {
            for handle_name in iter::once(type_name).chain(handle.iter_parents(ctx)) {
                match handle_name {
                    TypeName::VK_DEVICE => return FunctionType::Device,
                    TypeName::VK_INSTANCE => return FunctionType::Instance,
                    _ => (),
                }
            }
        }

        FunctionType::Entry
    }

    fn table_doc(self, require: RequireLocation) -> String {
        match (self, require) {
            (FunctionType::Static, _) => String::from("Table for static function pointers."),
            (FunctionType::Entry, RequireLocation::Core { major, minor }) => {
                format!("Table for entry-level Vulkan {major}.{minor} function pointers.")
            }
            (FunctionType::Entry, RequireLocation::Extension { name }) => format!(
                "Table for entry-level `{}` function pointers.",
                name.original()
            ),
            (FunctionType::Instance, RequireLocation::Core { major, minor }) => {
                format!("Table for instance-level Vulkan {major}.{minor} function pointers.")
            }
            (FunctionType::Instance, RequireLocation::Extension { name }) => format!(
                "Table for instance-level `{}` function pointers.",
                name.original()
            ),
            (FunctionType::Device, RequireLocation::Core { major, minor }) => {
                format!("Table for device-level Vulkan {major}.{minor} function pointers.")
            }
            (FunctionType::Device, RequireLocation::Extension { name }) => format!(
                "Table for device-level `{}` function pointers.",
                name.original()
            ),
        }
    }

    fn table_name(self, require: RequireLocation) -> Ident {
        match (self, require) {
            (FunctionType::Static, _) => format_ident!("StaticFn"),
            (FunctionType::Entry, RequireLocation::Core { major, minor }) => {
                format_ident!("EntryFnV{major}_{minor}")
            }
            (FunctionType::Entry, RequireLocation::Extension { .. }) => unreachable!(),
            (FunctionType::Instance, RequireLocation::Core { major, minor }) => {
                format_ident!("InstanceFnV{major}_{minor}")
            }
            (FunctionType::Instance, RequireLocation::Extension { .. }) => {
                format_ident!("InstanceFn")
            }
            (FunctionType::Device, RequireLocation::Core { major, minor }) => {
                format_ident!("DeviceFnV{major}_{minor}")
            }
            (FunctionType::Device, RequireLocation::Extension { .. }) => {
                format_ident!("DeviceFn")
            }
        }
    }

    fn table_field(self, require: RequireLocation) -> Ident {
        match require {
            RequireLocation::Core { major, minor } => match self {
                FunctionType::Static => format_ident!("static_fn"),
                FunctionType::Entry => format_ident!("entry_fn_{major}_{minor}"),
                FunctionType::Instance => format_ident!("instance_fn_{major}_{minor}"),
                FunctionType::Device => format_ident!("device_fn_{major}_{minor}"),
            },
            RequireLocation::Extension { .. } => format_ident!("fp"),
        }
    }

    fn loader_name(self) -> Ident {
        match self {
            FunctionType::Static | FunctionType::Entry => format_ident!("Entry"),
            FunctionType::Instance => format_ident!("Instance"),
            FunctionType::Device => format_ident!("Device"),
        }
    }
}

pub fn generate_code(ctx: &Context, codemap: &mut CodeMap) -> Result<()> {
    debug!("generating loader code");
    let mut result = Ok(());

    #[derive(Default)]
    struct Table {
        fields: TokenStream,
        loaders: TokenStream,
        wrappers: TokenStream,
    }

    let mut tables: IndexMap<(FunctionType, OutputLocation), Table> = Default::default();
    let mut wrapper_failed = false;
    for command_item in ctx.items.commands.values() {
        let (name, required_by, command) = match command_item {
            CommandItem::Alias(alias) => match &ctx.items.commands[&alias.target] {
                CommandItem::Alias(..) => unreachable!(),
                CommandItem::Command(command) => (alias.name, alias.required_by, command),
            },
            CommandItem::Command(command) => (command.name, command.required_by, command),
        };
        let resolved_name = command.name;

        let function_type = FunctionType::of_command(ctx, command);
        for output in OutputLocation::all_of(required_by, GlobExport::No) {
            let octx = codemap.octx(output, ctx);

            let table_field = function_type.table_field(output.require);
            let table = tables.entry((function_type, output)).or_default();

            let wrapper_name = format_ident!("{}", name.prefix_and_tag_stripped().to_snek_case());
            let command_ty = octx.command_tokens(name, true);
            table.fields.extend(quote! {
                pub #wrapper_name: #command_ty,
            });

            trace!(?command, "generating");
            let methods = match ctx.wrapper_rules.get(resolved_name) {
                Some(functions) => itertools::Either::Right(functions),
                None => itertools::Either::Left(match wrapper(&octx, command, &wrapper_name) {
                    Ok(functions) => functions,
                    Err(UnhandledWrapperOutput { name, outputs }) => {
                        error!("Unhandled output for {}", name.original());
                        for (name, kind) in outputs {
                            error!("\t{} ({:?})", name.original(), kind);
                        }

                        wrapper_failed = true;
                        vec![]
                    }
                }),
            };

            let methods_code = methods.iter().map(
                |Function {
                     doc,
                     attributes,
                     is_const,
                     safety,
                     name_override,
                     generic_params,
                     inputs,
                     output,
                     content,
                 }| {
                    let constness = is_const.then(|| quote! { const });
                    let safety = match safety {
                        Safety::Default | Safety::Unsafe => quote! { unsafe },
                        Safety::Safe => quote! {},
                    };

                    let description = match function_type {
                        FunctionType::Static => "Static Function",
                        FunctionType::Entry => "Entry Function",
                        FunctionType::Instance => "Instance Function",
                        FunctionType::Device => "Device Function",
                    };

                    let name = name_override.as_ref().unwrap_or(&wrapper_name);
                    let ref_page_doc_comment =
                        crate::ref_page_doc_comment(command.name.original(), description);
                    let doc = if let Some(doc) = doc {
                        ref_page_doc_comment + "\n\n" + doc.as_str()
                    } else {
                        ref_page_doc_comment
                    };

                    let doc_alias = command.name.original();
                    let content = crate::replace_ident(
                        content.clone(),
                        &format_ident!("__table"),
                        &table_field,
                    );

                    let generics = generic_params.as_ref().map(|params| quote! { <#params> });
                    quote! {
                        #[doc = #doc]
                        #[doc(alias = #doc_alias)]
                        #attributes
                        pub #constness #safety fn #name #generics(#inputs) #output { #content }
                    }
                },
            );

            table.wrappers.extend(quote! { #(#methods_code)* });

            let panic_msg = format!("unable to load {}", name.original());
            let cstr = Literal::c_string(&CString::new(name.original()).unwrap());

            let params = command.params.values().map(|param| {
                let ty = (param.decl.ty)
                    .to_rust(Lifetime::PLACEHOLDER)
                    .tokens(&*octx);
                quote! { _: #ty }
            });

            let ret = command.return_type.as_ref().map(|ty| {
                let rust_ty = ty.to_rust(Lifetime::PLACEHOLDER).tokens(&*octx);
                quote! { -> #rust_ty }
            });

            table.loaders.extend(quote! {
                #wrapper_name: unsafe {
                    unsafe extern "system" fn #wrapper_name( #( #params ),* ) #ret {
                        panic!(#panic_msg)
                    }

                    let val = _f(#cstr);
                    if val.is_null() {
                        #wrapper_name
                    } else {
                        transmute(val)
                    }
                },
            });
        }
    }

    if wrapper_failed {
        result = Err(anyhow!(
            "one or more wrapper errors emitted, please adjust generator/rules/wrapper.rs"
        ));
    }

    for ((function_type, output), table) in tables.into_iter() {
        let octx = codemap.octx(output, ctx);
        let Table {
            fields,
            loaders,
            wrappers,
        } = table;

        let table_doc = function_type.table_doc(output.require);
        let table_name = function_type.table_name(output.require);
        let table_code = quote! {
            #[doc = #table_doc]
            #[derive(Clone)]
            pub struct #table_name {
                #fields
            }

            unsafe impl Send for #table_name {}
            unsafe impl Sync for #table_name {}

            impl #table_name {
                pub fn load<F: FnMut(&CStr) -> *const ffi::c_void>(mut f: F) -> Self {
                    Self::load_erased(&mut f)
                }

                fn load_erased(_f: &mut dyn FnMut(&CStr) -> *const ffi::c_void) -> Self {
                    Self { #loaders }
                }
            }
        };

        let loader_name = function_type.loader_name();
        let loader_code = match (output.require, function_type) {
            // All core loaders are defined manually in ash/src/loader.rs
            (RequireLocation::Core { major, minor }, _) => {
                let table_getter_setter = matches!(
                    function_type,
                    FunctionType::Entry | FunctionType::Instance | FunctionType::Device
                )
                .then(|| {
                    let getter_name = format_ident!("fp_v{major}_{minor}");
                    let setter_name = format_ident!("set_fp_v{major}_{minor}");
                    let table_field = function_type.table_field(output.require);
                    quote! {
                        #[inline]
                        pub fn #getter_name(&self) -> &crate::#table_name {
                            &self.#table_field
                        }

                        #[inline]
                        pub fn #setter_name(mut self, fp: #table_name) -> Self {
                            self.#table_field = fp;
                            self
                        }
                    }
                });

                let doc = output.provided_by_doc_comment();
                Some(quote! {
                    #[doc = #doc]
                    impl crate::#loader_name {
                        #table_getter_setter
                        #wrappers
                    }
                })
            }
            (RequireLocation::Extension { name }, FunctionType::Instance) => {
                let doc = format!(
                    "`{}` instance-level loader.\n\n\
                    Provides high-level function wrappers.\n\n\
                    Holds an [`vk::Instance`] handle. These functions may only be called with \
                        objects derived from this instance object.",
                    name.original()
                );

                Some(quote! {
                    #[doc = #doc]
                    #[derive(Clone)]
                    pub struct #loader_name {
                        pub(crate) fp: #table_name,
                        pub(crate) handle: vk::Instance,
                    }

                    impl #loader_name {
                        pub fn load(entry: &crate::Entry, instance: &crate::Instance) -> Self {
                            let handle = instance.handle;
                            let fp = #table_name::load(|name| unsafe {
                                transmute(entry.get_instance_proc_addr(handle, name))
                            });
                            Self { handle, fp }
                        }

                        #[inline]
                        pub fn fp(&self) -> &#table_name {
                            &self.fp
                        }

                        #[inline]
                        pub fn instance(&self) -> vk::Instance {
                            self.handle
                        }

                        #wrappers
                    }
                })
            }
            (RequireLocation::Extension { name }, FunctionType::Device) => {
                let doc = format!(
                    "`{}` device-level loader.\n\n\
                    Provides high-level function wrappers.\n\n\
                    Holds an [`vk::Device`] handle. These functions may only be called with \
                        objects derived from this device object.",
                    name.original()
                );

                Some(quote! {
                    #[doc = #doc]
                    #[derive(Clone)]
                    pub struct #loader_name {
                        pub(crate) fp: #table_name,
                        pub(crate) handle: vk::Device,
                    }

                    impl #loader_name {
                        pub fn load(instance: &crate::Instance, device: &crate::Device) -> Self {
                            let handle = device.handle;
                            let fp = #table_name::load(|name| unsafe {
                                transmute(instance.get_device_proc_addr(handle, name))
                            });
                            Self { handle, fp }
                        }

                        #[inline]
                        pub fn fp(&self) -> &#table_name {
                            &self.fp
                        }

                        #[inline]
                        pub fn device(&self) -> vk::Device {
                            self.handle
                        }

                        #wrappers
                    }
                })
            }
            _ => None,
        };

        octx.emit_tokens(quote! { #table_code #loader_code });
    }

    result
}

#[derive(Debug, Clone, Copy)]
enum WrapperOutputKind {
    UntaggedSingle,
    UntaggedArrayWithInput { input: VariableName },
    UntaggedArray,
    UntaggedDynamicArray,
    TaggedSingle,
    TaggedArray,
    TaggedDynamicArray,
}

#[derive(Debug)]
struct WrapperOutput<'a> {
    kind: WrapperOutputKind,
    param: &'a CommandParam,
    inner_ty: &'static Ty,
}

impl<'a> WrapperOutput<'a> {
    fn list(ctx: &Context, command: &'a Command) -> Vec<WrapperOutput<'a>> {
        command
            .params
            .values()
            .filter(|param| {
                param.length_of.is_empty() && matches!(&param.decl.ty, Ty::Ptr(_, Mutability::Mut))
            })
            .filter_map(|param| {
                let mut array = false;
                let mut array_length_unknown = false;
                let mut array_input = None;
                if let Some(Length::DefinedByParam(length_param)) = param.length {
                    array = true;
                    array_length_unknown = matches!(
                        command.params[&length_param].decl.ty,
                        Ty::Ptr(.., Mutability::Mut)
                    );

                    let all_array_params = &command.params[&length_param].length_of;
                    array_input = all_array_params.iter().find(|&array_param| {
                        let array_param = &command.params[array_param];
                        matches!(array_param.decl.ty, Ty::Ptr(.., Mutability::Not))
                    });
                }

                let Ty::Ptr(to, Mutability::Mut) = &param.decl.ty else {
                    unreachable!()
                };

                if to.is_opaque() && !array {
                    return None;
                }

                let mut tagged = false;
                if let Ty::ApiType(name) = to
                    && let TypeItem::Struct(struct_) = ctx.resolve_type(*name)
                    && struct_.p_next.is_some()
                {
                    tagged = true;
                }

                Some(WrapperOutput {
                    kind: match (array, tagged) {
                        (false, false) => WrapperOutputKind::UntaggedSingle,
                        (true, false) if let Some(&input) = array_input => {
                            WrapperOutputKind::UntaggedArrayWithInput { input }
                        }
                        (true, false) if array_length_unknown => {
                            WrapperOutputKind::UntaggedDynamicArray
                        }
                        (true, false) => WrapperOutputKind::UntaggedArray,
                        (false, true) => WrapperOutputKind::TaggedSingle,
                        (true, true) if array_length_unknown => {
                            WrapperOutputKind::TaggedDynamicArray
                        }
                        (true, true) => WrapperOutputKind::TaggedArray,
                    },
                    param,
                    inner_ty: to,
                })
            })
            .collect()
    }
}

fn param_ident(name: VariableName) -> Ident {
    let stripped = crate::strip_leading_p(name.original()).to_snek_case();
    crate::escape_ident(&stripped)
}

#[derive(Debug)]
struct WrapperParam {
    name: VariableName,
    ty: RustTy,
}

#[derive(Debug, Default)]
struct WrapperCallArg {
    param: Option<WrapperParam>,
    value: TokenStream,
    generic_param: Option<TokenStream>,
}

fn is_optional_const_slice(param: &CommandParam) -> bool {
    param.optional_at_depth(0) == Some(true)
        && matches!(
            (&param.decl.ty, &param.length),
            (
                Ty::Ptr(to, Mutability::Not),
                Some(Length::DefinedByParam(_)),
            ) if !to.is_void()
        )
}

impl WrapperCallArg {
    fn new(
        command: &Command,
        param: &CommandParam,
        wrapper_outputs: &[WrapperOutput],
        separate_len_wrapper: bool,
    ) -> WrapperCallArg {
        let name = param.decl.name;
        let ident = param_ident(name);

        if param.object_type_of.is_some() {
            return WrapperCallArg {
                value: quote! { T::TYPE },
                ..Default::default()
            };
        } else if param.object_handle_of.is_some() {
            return WrapperCallArg {
                param: Some(WrapperParam {
                    name,
                    ty: RustTy::Tokens(quote! { T }),
                }),
                value: quote! { #ident.as_raw() },
                generic_param: Some(quote! { T: Handle }),
            };
        }

        let output = wrapper_outputs
            .iter()
            .find(|output| ptr::addr_eq(output.param, param));
        if let Some(output) = output {
            match output.kind {
                WrapperOutputKind::UntaggedSingle
                | WrapperOutputKind::UntaggedArrayWithInput { .. } => {
                    return WrapperCallArg {
                        value: quote! { #ident.as_mut_ptr() },
                        ..Default::default()
                    };
                }
                WrapperOutputKind::UntaggedArray => {
                    return WrapperCallArg {
                        value: if output.inner_ty.is_void() {
                            quote! { #ident.as_mut_ptr().cast() }
                        } else {
                            quote! { #ident.as_mut_ptr() }
                        },
                        ..Default::default()
                    };
                }
                WrapperOutputKind::UntaggedDynamicArray => {
                    return WrapperCallArg {
                        value: if output.inner_ty.is_void() {
                            quote! { #ident.cast() }
                        } else {
                            quote! { #ident }
                        },
                        ..Default::default()
                    };
                }
                WrapperOutputKind::TaggedSingle => {
                    return WrapperCallArg {
                        param: Some(WrapperParam {
                            name,
                            ty: RustTy::Ref(
                                Box::new(output.inner_ty.to_rust(Lifetime::PLACEHOLDER)),
                                Lifetime::PLACEHOLDER,
                                Mutability::Mut,
                            ),
                        }),
                        value: quote! { #ident },
                        ..Default::default()
                    };
                }
                WrapperOutputKind::TaggedArray => {
                    return WrapperCallArg {
                        param: Some(WrapperParam {
                            name,
                            ty: RustTy::ArrayRef(
                                Box::new(output.inner_ty.to_rust(Lifetime::PLACEHOLDER)),
                                Lifetime::PLACEHOLDER,
                                Mutability::Mut,
                                None,
                            ),
                        }),
                        value: quote! { #ident.as_mut_ptr() },
                        ..Default::default()
                    };
                }
                WrapperOutputKind::TaggedDynamicArray => {
                    if separate_len_wrapper {
                        return WrapperCallArg {
                            param: None,
                            value: quote! { ptr::null_mut() },
                            ..Default::default()
                        };
                    } else {
                        return WrapperCallArg {
                            param: Some(WrapperParam {
                                name,
                                ty: RustTy::ArrayRef(
                                    Box::new(output.inner_ty.to_rust(Lifetime::PLACEHOLDER)),
                                    Lifetime::PLACEHOLDER,
                                    Mutability::Mut,
                                    None,
                                ),
                            }),
                            value: quote! { #ident.as_mut_ptr() },
                            ..Default::default()
                        };
                    }
                }
            }
        }

        let length_of_output = wrapper_outputs.iter().find(|output| {
            matches!(
                output.param.length,
                Some(Length::DefinedByParam(len)) if param.decl.name == len
            )
        });
        if let Some(output) = length_of_output {
            let length_of = param_ident(output.param.decl.name);
            match output.kind {
                WrapperOutputKind::UntaggedSingle | WrapperOutputKind::TaggedSingle => {
                    unreachable!()
                }
                WrapperOutputKind::TaggedArray => {
                    return WrapperCallArg {
                        value: quote! { #length_of.len() as _ },
                        ..Default::default()
                    };
                }
                WrapperOutputKind::UntaggedArrayWithInput { input } => {
                    let input = param_ident(input);
                    return WrapperCallArg {
                        value: quote! { #input.len() as _ },
                        ..Default::default()
                    };
                }
                WrapperOutputKind::UntaggedArray => {
                    return WrapperCallArg {
                        param: Some(WrapperParam {
                            name,
                            ty: param.decl.ty.to_rust(Lifetime::PLACEHOLDER),
                        }),
                        value: quote! { #ident },
                        ..Default::default()
                    };
                }
                WrapperOutputKind::UntaggedDynamicArray => {
                    return WrapperCallArg {
                        value: quote! { #ident },
                        ..Default::default()
                    };
                }
                WrapperOutputKind::TaggedDynamicArray => {
                    if separate_len_wrapper {
                        return WrapperCallArg {
                            value: quote! { #ident.as_mut_ptr() },
                            ..Default::default()
                        };
                    } else {
                        return WrapperCallArg {
                            value: quote! { &mut #ident },
                            ..Default::default()
                        };
                    }
                }
            }
        } else if let Some(&length_of) = param
            .length_of
            .iter()
            .find(|name| !is_optional_const_slice(&command.params[*name]))
        {
            let length_of = param_ident(length_of);
            return WrapperCallArg {
                value: quote! { #length_of.len() as _ },
                ..Default::default()
            };
        } else if let Some(&length_of) = param.length_of.first() {
            let length_of = param_ident(length_of);
            return WrapperCallArg {
                value: quote! { #length_of.map_or(0, |s| s.len()) as _ },
                ..Default::default()
            };
        }

        match (&param.decl.ty, &param.length) {
            (
                &Ty::Ptr(Ty::CPrimary(CPrimaryType::Void), mutability),
                Some(Length::DefinedByParam(_)),
            ) => WrapperCallArg {
                param: Some(WrapperParam {
                    name,
                    ty: RustTy::ArrayRef(
                        Box::new(RustTy::Tokens(quote! { u8 })),
                        Lifetime::PLACEHOLDER,
                        mutability,
                        None,
                    ),
                }),
                value: match mutability {
                    Mutability::Not => quote! { #ident.as_ptr().cast() },
                    Mutability::Mut => quote! { #ident.as_mut_ptr().cast() },
                },
                ..Default::default()
            },
            (
                Ty::Ptr(Ty::CPrimary(CPrimaryType::Char), Mutability::Not),
                Some(Length::NullTerminated),
            ) => {
                let cstr_ref = RustTy::Ref(
                    Box::new(RustTy::WithGenerics {
                        tokens: quote! { CStr },
                        generic_args: vec![],
                    }),
                    Lifetime::PLACEHOLDER,
                    Mutability::Not,
                );
                if param.optional_at_depth(0) == Some(true) {
                    WrapperCallArg {
                        param: Some(WrapperParam {
                            name,
                            ty: RustTy::WithGenerics {
                                tokens: quote! { Option },
                                generic_args: vec![cstr_ref],
                            },
                        }),
                        value: quote! { #ident.map_or(ptr::null(), |s| s.as_ptr()) },
                        ..Default::default()
                    }
                } else {
                    WrapperCallArg {
                        param: Some(WrapperParam { name, ty: cstr_ref }),
                        value: quote! { #ident.as_ptr() },
                        ..Default::default()
                    }
                }
            }
            (&Ty::ApiType(type_name), None) if type_name == TypeName::VK_BOOL32 => WrapperCallArg {
                param: Some(WrapperParam {
                    name,
                    ty: RustTy::Tokens(quote! { bool }),
                }),
                value: quote! { #ident as _ },
                ..Default::default()
            },
            (&Ty::ApiType(type_name), None)
                if type_name == TypeName::VK_INSTANCE || type_name == TypeName::VK_DEVICE =>
            {
                WrapperCallArg {
                    value: quote! { self.handle },
                    ..Default::default()
                }
            }
            (Ty::Ptr(to, Mutability::Not), None) if param.optional == [true] => WrapperCallArg {
                param: Some(WrapperParam {
                    name,
                    ty: RustTy::WithGenerics {
                        tokens: quote! { Option },
                        generic_args: vec![RustTy::Ref(
                            Box::new(to.to_rust(Lifetime::PLACEHOLDER)),
                            Lifetime::PLACEHOLDER,
                            Mutability::Not,
                        )],
                    },
                }),
                value: quote! {
                    match #ident {
                        Some(r) => r,
                        None => ptr::null_mut(),
                    }
                },
                ..Default::default()
            },
            (Ty::Ptr(to, Mutability::Not), None) if !to.is_opaque() => WrapperCallArg {
                param: Some(WrapperParam {
                    name,
                    ty: RustTy::Ref(
                        Box::new(to.to_rust(Lifetime::PLACEHOLDER)),
                        Lifetime::PLACEHOLDER,
                        Mutability::Not,
                    ),
                }),
                value: quote! { #ident },
                ..Default::default()
            },
            (Ty::Ptr(to, Mutability::Not), Some(Length::DefinedByParam(_)))
                if param.optional_at_depth(0) == Some(true) =>
            {
                WrapperCallArg {
                    param: Some(WrapperParam {
                        name,
                        ty: RustTy::WithGenerics {
                            tokens: quote! { Option },
                            generic_args: vec![RustTy::ArrayRef(
                                Box::new(to.to_rust(Lifetime::PLACEHOLDER)),
                                Lifetime::PLACEHOLDER,
                                Mutability::Not,
                                None,
                            )],
                        },
                    }),
                    value: quote! { #ident.map_or(ptr::null(), |s| s.as_ptr()) },
                    ..Default::default()
                }
            }
            (Ty::Ptr(to, Mutability::Not), Some(Length::DefinedByParam(_))) => WrapperCallArg {
                param: Some(WrapperParam {
                    name,
                    ty: RustTy::ArrayRef(
                        Box::new(to.to_rust(Lifetime::PLACEHOLDER)),
                        Lifetime::PLACEHOLDER,
                        Mutability::Not,
                        None,
                    ),
                }),
                value: quote! { #ident.as_ptr() },
                ..Default::default()
            },
            _ => WrapperCallArg {
                param: Some(WrapperParam {
                    name,
                    ty: param.decl.ty.to_rust(Lifetime::PLACEHOLDER),
                }),
                value: quote! { #ident },
                ..Default::default()
            },
        }
    }
}

struct WrapperData {
    generic_params: Option<TokenStream>,
    inputs: TokenStream,
    length_eq_asserts: TokenStream,
    call: TokenStream,
}

impl WrapperData {
    fn new(
        ctx: &Context,
        command: &Command,
        name: &Ident,
        wrapper_outputs: &[WrapperOutput],
        separate_len_wrapper: bool,
    ) -> WrapperData {
        let call_args: Vec<_> = command
            .params
            .values()
            .map(|param| WrapperCallArg::new(command, param, wrapper_outputs, separate_len_wrapper))
            .collect();

        let mut generic_param_iter = call_args
            .iter()
            .filter_map(|call_arg| call_arg.generic_param.as_ref())
            .peekable();
        let has_generic_params = generic_param_iter.peek().is_some();
        let generic_params = has_generic_params.then(|| quote! { #(#generic_param_iter),* });

        let param_code = call_args.iter().filter_map(|call_arg| {
            call_arg.param.as_ref().map(|wrapper_param| {
                let ident = param_ident(wrapper_param.name);
                let ty = wrapper_param.ty.tokens(ctx);
                quote! { #ident: #ty }
            })
        });
        let inputs = quote! { &self, #( #param_code ),* };

        let length_eq_asserts = command.params.values().flat_map(|param| {
            let mut asserts = Vec::new();
            if param.length_of.len() >= 2 {
                let base = param
                    .length_of
                    .iter()
                    .copied()
                    .find(|name| !is_optional_const_slice(&command.params[name]))
                    .expect("multi-slice length param should have at least one non-optional slice");
                let base_ident = param_ident(base);
                for &other in &param.length_of {
                    if other == base {
                        continue;
                    }
                    let other_ident = param_ident(other);
                    if is_optional_const_slice(&command.params[&other]) {
                        asserts.push(quote! {
                            if let Some(#other_ident) = #other_ident {
                                assert_eq!(#base_ident.len(), #other_ident.len());
                            }
                        });
                    } else {
                        asserts.push(quote! {
                            assert_eq!(#base_ident.len(), #other_ident.len());
                        });
                    }
                }
            }
            asserts
        });

        let arg_code = call_args.iter().map(|param| &param.value);
        let call = quote! { (self.__table.#name)( #( #arg_code ),* ) };

        WrapperData {
            generic_params,
            inputs,
            length_eq_asserts: quote! { #(#length_eq_asserts)* },
            call,
        }
    }
}

struct UnhandledWrapperOutput {
    name: CommandName,
    outputs: Vec<(VariableName, WrapperOutputKind)>,
}

fn wrapper(
    octx: &OutputContext,
    command: &Command,
    name: &Ident,
) -> Result<Vec<Function>, UnhandledWrapperOutput> {
    let call_ret_result =
        matches!(command.return_type, Some(Ty::ApiType(name)) if name == TypeName::VK_RESULT);
    let wrapper_outputs = WrapperOutput::list(octx, command);

    let WrapperData {
        generic_params,
        inputs,
        length_eq_asserts,
        call,
    } = WrapperData::new(octx, command, name, &wrapper_outputs, false);

    match wrapper_outputs.as_slice() {
        [] => {
            let mut return_value = call;
            let mut output = TokenStream::new();
            if call_ret_result {
                return_value.extend(quote! { .result() });
                output = quote! { -> VkResult<()> };
            } else if let Some(Ty::ApiType(name)) = command.return_type
                && name == TypeName::VK_BOOL32
            {
                return_value.extend(quote! { > 0 });
                output = quote! { -> bool };
            } else if let Some(return_ty) = &command.return_type {
                let return_ty = return_ty.to_rust(Lifetime::PLACEHOLDER).tokens(&**octx);
                output = quote! { -> #return_ty };
            };

            Ok(vec![Function {
                generic_params,
                inputs,
                output,
                content: quote! {
                    #length_eq_asserts
                    #return_value
                },
                ..Default::default()
            }])
        }
        [
            output @ WrapperOutput {
                kind: WrapperOutputKind::UntaggedSingle,
                ..
            },
        ] => {
            let param = param_ident(output.param.decl.name);
            let bool32 =
                matches!(output.inner_ty, &Ty::ApiType(name) if name == TypeName::VK_BOOL32);

            let return_value = match (call_ret_result, bool32) {
                (false, false) => quote! { #call; #param.assume_init() },
                (true, false) => quote! { #call.assume_init_on_success(#param) },
                (false, true) => quote! { #call; #param.assume_init() > 0 },
                (true, true) => quote! { #call.result()?; Ok(#param.assume_init() > 0) },
            };

            let inner_ty = output
                .inner_ty
                .to_rust(Lifetime::PLACEHOLDER)
                .tokens(&**octx);
            let output = match (call_ret_result, bool32) {
                (false, false) => quote! { -> #inner_ty },
                (true, false) => quote! { -> VkResult<#inner_ty> },
                (false, true) => quote! { -> bool },
                (true, true) => quote! { -> VkResult<bool> },
            };

            Ok(vec![Function {
                generic_params,
                inputs,
                output,
                content: quote! {
                    #length_eq_asserts
                    let mut #param = MaybeUninit::uninit();
                    #return_value
                },
                ..Default::default()
            }])
        }
        [
            output @ WrapperOutput {
                kind: WrapperOutputKind::UntaggedArray,
                ..
            },
        ] => {
            let count = match &output.param.length {
                Some(Length::DefinedByParam(count)) => param_ident(*count),
                _ => unreachable!(),
            };

            let data = param_ident(output.param.decl.name);
            let inner_ret_ty = if output.inner_ty.is_void() {
                quote! { u8 }
            } else {
                output
                    .inner_ty
                    .to_rust(Lifetime::PLACEHOLDER)
                    .tokens(&**octx)
            };

            let return_value = if call_ret_result {
                quote! { #call.set_vec_len_on_success(#data, #count) }
            } else {
                quote! { #call; #data.set_len(#count); #data }
            };
            Ok(vec![Function {
                generic_params,
                inputs,
                output: if call_ret_result {
                    quote! { -> VkResult<Vec<#inner_ret_ty>> }
                } else {
                    quote! { -> Vec<#inner_ret_ty> }
                },
                content: quote! {
                    #length_eq_asserts
                    let mut #data = Vec::<#inner_ret_ty>::with_capacity(#count);
                    #return_value
                },
                ..Default::default()
            }])
        }
        [
            output @ WrapperOutput {
                kind: WrapperOutputKind::UntaggedDynamicArray,
                ..
            },
        ] => {
            let count = match &output.param.length {
                Some(Length::DefinedByParam(count)) => param_ident(*count),
                _ => unreachable!(),
            };

            let data = param_ident(output.param.decl.name);
            let explicit_data_ty = output.inner_ty.is_void().then(|| quote! { : *mut u8 });
            let inner_ret_ty = if output.inner_ty.is_void() {
                quote! { u8 }
            } else {
                output
                    .inner_ty
                    .to_rust(Lifetime::PLACEHOLDER)
                    .tokens(&**octx)
            };

            let closure_args = quote! { #count, #data #explicit_data_ty };
            let return_value = if call_ret_result {
                quote! { read_into_uninitialized_vector(|#closure_args| #call) }
            } else {
                quote! {
                    read_into_uninitialized_vector(|#closure_args| {
                        #call;
                        vk::Result::SUCCESS
                    })
                    .unwrap()
                }
            };
            Ok(vec![Function {
                generic_params,
                inputs,
                output: if call_ret_result {
                    quote! { -> VkResult<Vec<#inner_ret_ty>> }
                } else {
                    quote! { -> Vec<#inner_ret_ty> }
                },
                content: quote! {
                    #length_eq_asserts
                    #return_value
                },
                ..Default::default()
            }])
        }
        [
            output @ WrapperOutput {
                kind: WrapperOutputKind::UntaggedArrayWithInput { input },
                ..
            },
        ] => {
            let input = param_ident(*input);
            let param = param_ident(output.param.decl.name);
            let inner_ty = output
                .inner_ty
                .to_rust(Lifetime::PLACEHOLDER)
                .tokens(&**octx);
            Ok(vec![Function {
                generic_params,
                inputs,
                output: quote! {
                    -> core::result::Result<Vec<#inner_ty>, (Vec<#inner_ty>, vk::Result)>
                },
                // TODO: is it correct that there's no length_eq_asserts here?
                content: quote! {
                    let mut #param = Vec::with_capacity(#input.len());
                    let err_code = #call;
                    #param.set_len(#input.len());
                    match err_code {
                        vk::Result::SUCCESS => Ok(#param),
                        _ => Err((#param, err_code)),
                    }
                },
                ..Default::default()
            }])
        }
        [
            WrapperOutput {
                kind: WrapperOutputKind::TaggedSingle | WrapperOutputKind::TaggedArray,
                ..
            },
        ] => {
            let return_value = if call_ret_result {
                quote! { #call.result() }
            } else {
                call
            };

            Ok(vec![Function {
                generic_params,
                inputs,
                output: if call_ret_result {
                    quote! { -> VkResult<()> }
                } else {
                    quote! {}
                },
                content: quote! {
                    #length_eq_asserts
                    #return_value
                },
                ..Default::default()
            }])
        }
        [
            output @ WrapperOutput {
                kind: WrapperOutputKind::TaggedDynamicArray,
                ..
            },
        ] => {
            let Some(Length::DefinedByParam(count)) = &output.param.length else {
                unreachable!()
            };

            let Ty::Ptr(count_ty, Mutability::Mut) = &command.params[count].decl.ty else {
                unreachable!();
            };

            let count = param_ident(*count);
            let count_ty = count_ty.to_rust(Lifetime::PLACEHOLDER).tokens(&**octx);
            let data = param_ident(output.param.decl.name);

            let len_wrapper = WrapperData::new(octx, command, name, &wrapper_outputs, true);
            let len_call = len_wrapper.call;
            let len_name = format_ident!("{name}_len");
            let len_return_value = if call_ret_result {
                quote! { #len_call.assume_init_on_success(#count).map(|c| c as usize) }
            } else {
                quote! { #len_call; #count.assume_init() as usize }
            };

            let call_bail = call_ret_result.then(|| quote! { .result()? });
            let return_value = call_ret_result.then(|| quote! { Ok(()) });
            Ok(vec![
                Function {
                    name_override: Some(len_name),
                    generic_params: len_wrapper.generic_params,
                    inputs: len_wrapper.inputs,
                    output: if call_ret_result {
                        quote! { -> VkResult<usize> }
                    } else {
                        quote! { -> usize }
                    },
                    content: quote! {
                        let mut #count = MaybeUninit::uninit();
                        #len_return_value
                    },
                    ..Default::default()
                },
                Function {
                    generic_params,
                    inputs,
                    output: if call_ret_result {
                        quote! { -> VkResult<()> }
                    } else {
                        quote! {}
                    },
                    content: quote! {
                        let mut #count = #data.len() as #count_ty;
                        #call #call_bail;
                        assert_eq!(#count as usize, #data.len());
                        #return_value
                    },
                    ..Default::default()
                },
            ])
        }
        multiple => Err(UnhandledWrapperOutput {
            name: command.name,
            outputs: multiple
                .iter()
                .map(|output| (output.param.decl.name, output.kind))
                .collect(),
        }),
    }
}

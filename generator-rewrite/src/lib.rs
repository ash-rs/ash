//! The code generator of `ash`.
//!
//! [`generate`] takes the analysis of the Vulkan registry (`analysis::Analysis`), the sources
//! of the hand-written overrides in `rules/builder.rs` and `rules/wrapper.rs`, and the output
//! directory, and writes the generated modules of the `ash` crate into it. In four steps:
//!
//! 1. Parse the rules and build the [`Context`]: the analysis result plus the rules, and the
//!    mapping from registry names to Rust names (its implementation of the `RustTokens` trait
//!    of `analysis`).
//! 2. `item::generate_code` emits the definitions: structs and their builders, enums, flags,
//!    handles, aliases, constants and function pointer types, one module in `item/` per kind of
//!    item.
//! 3. [`loader::generate_code`] emits the function pointer tables, the loaders of the extensions
//!    and the wrapper methods.
//! 4. `output::CodeMap::write` assembles the files from the tokens that were collected per
//!    module, formats them with `prettyplease` and syncs them to disk, removing files that are no
//!    longer generated.
//!
//! The crate also contains the binary that runs this for the repository; see `main.rs`. The
//! `README.md` of this directory documents the generator for whoever updates Vulkan-Headers and
//! for reviewers: the update workflow, the layout of the generated code, the naming rules and the
//! rules files.

mod item;
pub mod loader;
mod output;
mod platform_types;
mod rules;

use crate::{
    output::{CodeMap, OutputContext},
    rules::{BuilderRules, WrapperRules},
};
use analysis::{
    Analysis, AnalysisResult,
    name::{
        CMacroName, CommandName, ConstantName, EnumeratorName, FuncPointerName, PlatformTypeName,
        TypeName, VariableName,
    },
    rust::{Lifetime, RustTokens},
};
use heck::{ToShoutySnekCase, ToSnekCase};
use proc_macro2::{Group, TokenStream, TokenTree};
use quote::{format_ident, quote};
use regex::Regex;
use std::{borrow::Cow, fmt::Display, io, ops::Deref, path::Path, sync::LazyLock};
use syn::Ident;
use tracing::debug;

pub fn generate(
    analysis: &Analysis,
    builder_rules_src: &str,
    wrapper_rules_src: &str,
    output_path: impl AsRef<Path>,
) -> io::Result<()> {
    debug!("building codemap");

    let ctx = Context {
        analysis: analysis.result(),
        builder_rules: BuilderRules::new(&syn::parse_file(builder_rules_src).unwrap()),
        wrapper_rules: WrapperRules::new(&syn::parse_file(wrapper_rules_src).unwrap()),
    };

    let mut codemap = CodeMap::default();
    item::generate_code(&ctx, &mut codemap);
    loader::generate_code(&ctx, &mut codemap);

    codemap.write(&ctx, output_path)
}

fn ref_page_doc_comment(target: &str, description: impl Display) -> String {
    let valid = target.starts_with("PFN_")
        || matches!(
            target.get(0..2).map(|ab| ab.eq_ignore_ascii_case("vk")),
            Some(true)
        );

    let refpage = if valid {
        format!(
            "[Reference Page]\
            (https://docs.vulkan.org/refpages/latest/refpages/source/{target}.html)"
        )
    } else {
        "<s>Vulkan Manual Page</s>".into()
    };

    format!("{} · {}", refpage, description)
}

/// Doc comment for a command that a feature or extension deprecates, pointing to the section of
/// the specification that explains why.  Commands are deliberately not marked with
/// `#[deprecated]`: the older functionality is still valid and widely supported.
fn deprecation_doc_comment(explanationlink: &str) -> TokenStream {
    let doc = format!(
        "Deprecated: <https://docs.vulkan.org/spec/latest/appendices/legacy.html#{explanationlink}>"
    );
    quote! { #[doc = #doc] }
}

/// Attribute for a C macro that a feature or extension deprecates.
fn deprecation_attribute(explanationlink: &str) -> TokenStream {
    let reason =
        format!("<https://docs.vulkan.org/spec/latest/appendices/legacy.html#{explanationlink}>");
    quote! { #[deprecated = #reason] }
}

fn expand_doc_comment(doc: &str) -> Cow<'_, str> {
    static DOC_LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<<([\w-]+)>>").unwrap());
    DOC_LINK.replace_all(
        doc,
        // There is no trivial docs.vulkan.org link, but the only existing <#devsandqueues-lost-device>
        // seems to require a link to https://docs.vulkan.org/spec/latest/chapters/devsandqueues.html#devsandqueues-lost-device.
        "<https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html#${1}>",
    )
}

fn strip_leading_p(s: &'static str) -> &'static str {
    let mut leading_p_count = 0;
    for c in s.chars() {
        if c == 'p' {
            leading_p_count += 1;
        } else if c.is_ascii_uppercase() {
            break;
        } else {
            leading_p_count = 0;
            break;
        }
    }

    s.strip_prefix(&"p".repeat(leading_p_count)).unwrap()
}

fn escape_ident(name: &str) -> Ident {
    if name == "type" {
        return format_ident!("ty");
    }

    // tries to prepend an underscore in case the name is not a valid identifier
    syn::parse_str(name).unwrap_or_else(|_| format_ident!("_{name}"))
}

#[derive(Debug)]
pub struct Context<'a> {
    analysis: &'a AnalysisResult,
    builder_rules: BuilderRules,
    wrapper_rules: WrapperRules,
}

impl<'a> Deref for Context<'a> {
    type Target = AnalysisResult;

    fn deref(&self) -> &'a Self::Target {
        self.analysis
    }
}

impl Context<'_> {
    fn constant_token_from_prefix_stripped(&self, prefix_stripped: &str) -> Ident {
        if let Some(without_extension) = prefix_stripped.strip_suffix("EXTENSION_NAME") {
            syn::parse_str(&format!("{without_extension}NAME")).unwrap()
        } else {
            syn::parse_str(prefix_stripped).unwrap()
        }
    }

    fn constant_token(&self, name: ConstantName) -> Ident {
        let constant_item = &self.items.constants[&name];
        self.constant_token_from_prefix_stripped(
            name.prefix_stripped(constant_item.required_by.library),
        )
    }
}

impl RustTokens for Context<'_> {
    fn variable_token(&self, name: VariableName) -> Ident {
        let snek = name.original().to_snek_case();
        crate::escape_ident(&snek)
    }

    fn type_tokens(
        &self,
        name: TypeName,
        qualified: bool,
        lifetime: Option<&Lifetime>,
    ) -> TokenStream {
        let required_by = self.type_required_by(name);
        let ident: Ident = syn::parse_str(name.prefix_stripped(required_by.library)).unwrap();
        let path = qualified.then(|| quote! { vk:: });
        let lifetime_tokens = self.type_has_lifetime(name).then(|| {
            let placeholder_lifetime = Lifetime::placeholder();
            let lifetime = lifetime.unwrap_or(&placeholder_lifetime);
            quote! { <#lifetime> }
        });

        quote! { #path #ident #lifetime_tokens }
    }

    fn func_pointer_tokens(&self, name: FuncPointerName, qualified: bool) -> TokenStream {
        let ident: Ident = syn::parse_str(name.original()).unwrap();
        let path = qualified.then(|| quote! { vk:: });
        quote! { #path #ident }
    }

    fn command_tokens(&self, name: CommandName, qualified: bool) -> TokenStream {
        let ident: Ident = syn::parse_str(&format!("PFN_{}", name.original())).unwrap();
        let path = qualified.then(|| quote! { vk:: });
        quote! { #path #ident }
    }

    fn constant_tokens(&self, name: ConstantName, qualified: bool) -> TokenStream {
        let ident = self.constant_token(name);
        let path = qualified.then(|| quote! { vk:: });
        quote! { #path #ident }
    }

    fn enumerator_tokens(
        &self,
        name: EnumeratorName,
        type_name: TypeName,
        qualified: bool,
    ) -> TokenStream {
        let (type_name_untagged, tag) = type_name.split_tag();

        let maybe_tag_stripped = if tag.is_empty() {
            name.original()
        } else {
            let suffix = format!("_{tag}");
            name.original()
                .strip_suffix(&suffix)
                .unwrap_or(name.original())
        };

        let prefix = if type_name == TypeName::VK_RESULT {
            String::from("VK_")
        } else if type_name == TypeName::new("VkHdrSmpteSt209450PowerPreferenceGOOGLE") {
            // Inconsistent prefix.
            // And no, I tried, we can't simply prepend _ to every number,
            // because then VK_VIDEO_ENCODE_AV1_PREDICTION_MODE_INTRA_ONLY breaks :(
            String::from("VK_HDR_SMPTE_ST_209450_POWER_PREFERENCE_")
        } else {
            let mut prefix = type_name_untagged
                .replace("FlagBits", "")
                .TO_SHOUTY_SNEK_CASE();

            // add _ before trailing number
            if prefix.ends_with(|c: char| c.is_ascii_digit()) {
                prefix.insert(prefix.len() - 1, '_');
            }

            prefix + "_"
        };

        let Some(prefix_stripped) = maybe_tag_stripped.strip_prefix(&prefix) else {
            panic!(
                "Unable to strip {:?} prefix from {:?}",
                prefix, maybe_tag_stripped
            );
        };
        let bit_stripped = prefix_stripped.replace("_BIT", "");

        let shouty = bit_stripped.TO_SHOUTY_SNEK_CASE();
        let ident = syn::parse_str(&shouty).unwrap_or_else(|_| format_ident!("TYPE_{shouty}"));

        let path = qualified.then(|| {
            let bits_name = self.type_tokens(type_name, true, None);
            quote! { #bits_name:: }
        });

        quote! { #path #ident }
    }

    fn cmacro_tokens(&self, name: CMacroName, qualified: bool) -> TokenStream {
        let ident: Ident = if self.items.cmacros[&name].has_args() {
            syn::parse_str(&name.prefix_stripped().to_ascii_lowercase()).unwrap()
        } else {
            syn::parse_str(name.prefix_stripped()).unwrap()
        };

        let path = qualified.then(|| quote! { vk:: });
        quote! { #path #ident }
    }

    fn platform_type_tokens(&self, name: PlatformTypeName, qualified: bool) -> TokenStream {
        let ident: Ident = syn::parse_str(name.original()).unwrap();
        let path = qualified.then(|| quote! { vk:: });
        quote! { #path #ident }
    }
}

#[derive(Debug, Clone, Default)]
enum Safety {
    #[default]
    Default,
    Safe,
    Unsafe,
}

#[derive(Debug, Clone, Default)]
struct Function {
    /// Also includes doc comments!
    pub attributes: TokenStream,
    pub safety: Safety,
    /// To be used in place of a default name
    pub name_override: Option<Ident>,
    /// e.g. Some(`T: vk::Handle`)
    pub generic_params: Option<TokenStream>,
    /// e.g. `&self, a: i32`
    pub inputs: TokenStream,
    /// e.g. `-> i32` or empty
    pub output: TokenStream,
    /// e.g. `let b = a + 64; b`
    pub content: TokenStream,
}

fn replace_ident(tokens: TokenStream, from: &Ident, to: &Ident) -> TokenStream {
    tokens
        .into_iter()
        .map(|tree| match tree {
            TokenTree::Ident(ident) if &ident == from => TokenTree::Ident(to.clone()),
            TokenTree::Group(group) => {
                let new_tokens = replace_ident(group.stream(), from, to);
                TokenTree::Group(Group::new(group.delimiter(), new_tokens))
            }
            other => other,
        })
        .collect()
}

# The code generator

`generator-rewrite` generates the `ash` crate in `ash-rewrite/` from the Vulkan registry: the
`vk.xml` and `video.xml` of [Vulkan-Headers]. This document is for whoever updates the registry or
adds an extension, and for whoever reviews the generator. Each section names the files that
implement what it describes. Paths are relative to the repository root.

[Vulkan-Headers]: https://github.com/KhronosGroup/Vulkan-Headers

Never edit a file in `ash-rewrite/src/generated/` by hand: the next run overwrites or deletes it.
Change the registry, the generator or a rule in `generator-rewrite/rules/`, run the generator, and
commit its output.

## Orientation

### The three crates

| Crate | Role |
| --- | --- |
| `analysis/` | Parses the registry and resolves it into a model: every type, command, constant and macro, each with the core versions and extensions that require it. |
| `generator-rewrite/` | Turns the model into Rust code: definitions, builders, function-pointer tables and the wrapper methods on the loaders. |
| `ash-rewrite/` | The generated `ash` crate (the package is called `ash`) and its hand-written part. |

`generator-rewrite/src/main.rs` runs the whole pipeline:

```
generator-rewrite/Vulkan-Headers/registry/vk.xml, video.xml
  │  analysis::Analysis::new("generator-rewrite/Vulkan-Headers")
  │     xml::Registry          raw view of one file, one struct per kind of XML element
  │     item::Items            resolved items; each records the core versions and extensions
  │                            that require it, in registry order
  ▼
analysis::AnalysisResult
  │  generator_rewrite::generate(&analysis, builder_rules, wrapper_rules,
  │                               "ash-rewrite/src/generated")
  │     Context                 the analysis result plus the parsed rules; also maps registry
  │                            names to Rust names
  │     item::generate_code     definitions: structs, enums, flags, handles, aliases, builders,
  │                            constants, function pointer types
  │     loader::generate_code   function pointer tables and wrapper methods
  ▼
output::CodeMap                 tokens, keyed by the module they belong to
  │     CodeMap::write          assembles the files and formats them with prettyplease
  │     VirtualRustFs::sync_to  adds, rewrites and removes files in ash-rewrite/src/generated
  ▼
ash-rewrite/src/generated/
```

The hand-written overrides in `generator-rewrite/rules/builder.rs` and
`generator-rewrite/rules/wrapper.rs` are not compiled: `main.rs` embeds them with `include_str!`,
and `generate` parses them with `syn` when it runs.

### Running it

```sh
git submodule update --init --checkout generator-rewrite/Vulkan-Headers  # once per clone
cargo run -p generator-rewrite                                          # from the repo root
```

- The paths in `main.rs` are relative, so the generator has to run from the repository root.
- A run takes a few seconds, and the generator itself prints nothing. It rewrites all of
  `ash-rewrite/src/generated/` (534 files at the moment). The output is deterministic.
- Logging goes through `tracing` and is configured with `RUST_LOG`:

  | `RUST_LOG` | Shows |
  | --- | --- |
  | unset | Nothing but errors, so a silent run is a clean run. |
  | `debug` | The phases: reading and parsing each registry file, collecting the items, generating each kind of code, writing the files. |
  | `trace` | Every registry node and every item while it is processed. About 15,000 lines; redirect them to a file. |

  A target narrows it down, for example `RUST_LOG=generator_rewrite::loader=debug`. A value that
  cannot be parsed is reported and ignored, which also hides errors.

### What ends up where

```
ash-rewrite/src/generated/
├── mod.rs                declares the modules below
├── vk.rs                 the re-exports that make up `ash::vk`
├── platform_types.rs     one type alias per external platform type
├── vk1_0.rs … vk1_4.rs   the core versions
├── <tag>/mod.rs          one module per vendor tag: `amd`, `ext`, `khr`, `nv`, …
├── <tag>/<name>.rs       one per extension: `khr/swapchain.rs`, `ext/debug_utils.rs`, …
└── video/
    ├── mod.rs
    └── <name>.rs         the extensions of `video.xml`: `video/codec_h264std.rs`, …
```

`VK_<tag>_<name>` becomes `<tag>/<name>`: the tag is lowercased and the name converted to snake
case, with a leading underscore if it starts with a digit (`VK_KHR_16bit_storage` →
`khr::_16bit_storage`). `vulkan_video_codec_<name>` becomes `video::codec_<name>`. The file of a
version or extension starts with a doc line (a link to the reference page and the version or
extension name) and `#![doc(alias = "VK_…")]`, so that rustdoc searches find it under its registry
name.

A module file holds up to three kinds of content:

1. `impl` blocks that add enumerators and flag bits to types defined elsewhere. Each carries a
   `Provided by …` doc line that links to the module. Rustdoc shows all `impl` blocks of a type
   on one page, and this line tells where each group of constants comes from.
2. `NAME` and `SPEC_VERSION` of an extension, and the function-pointer tables, loaders and wrapper
   methods. None of these are re-exported into `vk`.
3. A `pub(crate) mod items { … }` with the definitions that are re-exported into `vk`. It is
   followed by `pub use items::*;`, so the definitions are also reachable through the module
   itself: `ash::vk::SwapchainCreateInfoKHR` and `ash::khr::swapchain::SwapchainCreateInfoKHR`.

`vk.rs` re-exports `crate::platform_types::*`, the traits of the crate (`Handle`,
`TaggedStructure`, `Extends`, `LayerSettingValue`), `super::<path>::items::*` of every module, and
for every extension `super::<path>::SPEC_VERSION as <TAG>_<NAME>_SPEC_VERSION`, likewise `NAME`.

## Updating Vulkan-Headers

The registry is the submodule `generator-rewrite/Vulkan-Headers`.

```sh
# 1. Check the submodule out (once per clone).
git submodule update --init --checkout generator-rewrite/Vulkan-Headers

# 2. Move it to the new release, a tag of https://github.com/KhronosGroup/Vulkan-Headers
#    such as v1.4.370 or vulkan-sdk-1.4.370.0, and record the new commit.
git -C generator-rewrite/Vulkan-Headers checkout v1.4.370
git add generator-rewrite/Vulkan-Headers

# 3. Regenerate from the repository root. Everything it prints is meant for you.
cargo run -p generator-rewrite

# 4. Look at the result.
git status --short
git diff --stat
```

If the generator panics or logs an error, see [when the generator needs attention][attention].
Otherwise review the diff. A routine update consists of:

- `HEADER_VERSION` in `vk1_0.rs` is the `VK_HEADER_VERSION` of the new registry.
- A new extension adds `<tag>/<name>.rs`, a line in `<tag>/mod.rs` (and a new `<tag>/mod.rs` plus
  a line in `mod.rs` for a new vendor tag), and three lines in `vk.rs`.
- An extension that is no longer `supported="vulkan"` loses its module and its lines.
- New enumerators and flag bits appear as `pub const` lines in `impl` blocks: in the module of
  the extension, or in `vk1_<minor>.rs` for a new core version.
- A new command adds a field to a function-pointer table and a wrapper method, in the module of
  its extension or, if it is promoted, in the core version that promotes it. A promoted command
  keeps its table entry and wrapper in the module of the extension; only its `PFN_` type moves.
- Values of existing enumerators should not change. If they do, find out why before committing.

Commit the submodule and the generated files together. The generator does not warn about rules for
commands or members that no longer exist, so when an extension disappears, check whether
`generator-rewrite/rules/` mentions it.

Before pushing, run what CI (`.github/workflows/ci.yml`) runs:

| Job | Commands |
| --- | --- |
| `generated` | `cargo run -p generator-rewrite`, then `git status --porcelain` must print nothing. |
| `check` | `cargo check --workspace --all-targets --all-features` |
| `test` | `cargo test --workspace --all-targets` and `cargo test --workspace --doc`, each also with `-F provisional` |
| `fmt` | `cargo fmt --all -- --check` |
| `clippy` | `cargo clippy -p ash -p ash-window --no-default-features -- -D warnings`, `cargo clippy --workspace --all-targets --all-features -- -D warnings` and `cargo clippy --workspace --all-targets -- -D warnings`, for the targets of the job's matrix (the last two not for `aarch64-apple-ios`) |
| `docs` | `RUSTDOCFLAGS=-Dwarnings cargo doc --all --all-features --no-deps --document-private-items` |
| `check_msrv` | `cargo check` of a copy of `ash-rewrite` with Rust 1.81.0, with `--all-features` and with `--no-default-features` |

The `test` job needs the Vulkan loader (`libvulkan-dev` on Ubuntu) and the submodule.

## When the generator needs attention

The generator does not guess. Registry input that it does not understand makes it panic, and a
command whose outputs it cannot wrap is reported as an error and left without a wrapper. Both are
deliberate: they ask for a decision instead of producing bindings that quietly differ from the
registry.

### It panics

Nothing is written when the analysis or the generation panics, so the tree on disk stays as it
was. The message names the problem, usually together with the offending item:

| Message | Raised in | Meaning |
| --- | --- | --- |
| `unknown type "X"` | `Ty::from_c`, `analysis/src/decl.rs` | `X` is neither a C type, a registry type, a function pointer type nor a platform type. In practice a new external platform type; see [platform types](#platform-types). |
| `Unable to strip "…" prefix from "…"` | `Context::enumerator_tokens`, `generator-rewrite/src/lib.rs` | An enumerator whose name does not start with the prefix derived from its enum type; see [naming rules](#naming-rules). |
| `not implemented: deprecated="…"` | `Deprecated::from_node`, `analysis/src/xml.rs` | A value of the `deprecated` attribute that did not exist so far. |
| `CDeclParseError { kind, tokens }` | `CDecl::from_xml`, `analysis/src/xml.rs` | A C declaration that the parser in `analysis/src/xml/cdecl.rs` does not support. The tokens are listed. |
| `UnbalancedBrackets`, `EmptySet`, `NonAsciiInput` | `Feature::from_node`, `Extension::from_node`, `Require::from_node`, `analysis/src/xml.rs` | A `depends` attribute that the parser in `analysis/src/xml/depends.rs` rejects. |
| ``unexpected `<tag>` in C declaration``, ``unexpected `<tag>` in define`` | `analysis/src/xml.rs` | An unknown element inside a type declaration or a `#define`. |
| `bitfield should be large enough`, `bitfield not fully used` | `Struct::new`, `analysis/src/item/struct_.rs` | Bitfields that do not add up to 32 bits. |
| `expected there to be at most one length specifier` | `Command::new`, `analysis/src/item/function.rs` | A command parameter with more than one `len` or `altlen`. |
| `cmds should have params` | `FunctionType::of_command`, `generator-rewrite/src/loader.rs` | A command without parameters. |
| `no rule specified`, `rule already exists`, `function with replace attr should have body`, `explicit panic` | `BuilderRules::new`, `WrapperRules::new`, `generator-rewrite/src/rules.rs` | A malformed rules file. |
| a `syn` error such as ``Error("expected `!`")`` | `generate`, `generator-rewrite/src/lib.rs` | A syntax error in a rules file. To tell which one, compare the line of `lib.rs` that the panic names with the two `syn::parse_file` calls in `generate`. |

To find the cause:

1. `RUST_LOG=debug` shows the phase the panic is in.
2. `RUST_LOG=trace` shows the element. The last line before the panic carries the span of the
   element being processed, for example
   `xml{path=…}:type{node="<type category='struct' name='VkApplicationInfo'>"}`.
3. `cargo run -p analysis --example dump` writes the whole resolved model as `Debug` output to a
   file in the temporary directory.

Then handle the new input where it belongs: in `analysis` when the registry uses a construct that
the parsers do not understand yet, in the generator when a name or a declaration needs a decision.
Do not work around it by editing the registry or the generated files.

### It logs an error

The generator finishes with exit status 0 and the tree compiles, but stderr says:

```
ERROR generator_rewrite::loader: Unhandled output for vkGetDeviceFaultInfoEXT
ERROR generator_rewrite::loader: 	pFaultCounts (TaggedSingle)
ERROR generator_rewrite::loader: 	pFaultInfo (TaggedSingle)
```

`wrapper` in `generator-rewrite/src/loader.rs` generates a wrapper for a command with no output
parameter or with exactly one of the kinds listed under [output parameters](#output-parameters).
This command has two, so it only gets its entry in the function-pointer table. The raw function
pointer stays available through the table, but there is no wrapper method. The error is logged once
per module the command is generated into, so a command provided by two extensions appears twice.

Write a wrapper rule for the command in `generator-rewrite/rules/wrapper.rs` (see
[overriding generated code](#overriding-generated-code)); the parameters and kinds in the message
tell what has to be returned. Every command of the current registry that needs this has a rule
there.

The only other error is `invalid syntax generated` from `generator-rewrite/src/output/vfs.rs`: the
tokens of one output file do not parse as Rust. The file is written unformatted instead and will
not compile. Only a change to the generator can cause this.

### The generated code does not compile

The generated code is written against the hand-written part of `ash-rewrite`, which the generator
cannot change: the traits and helpers in `ash-rewrite/src/lib.rs`, the loaders `Entry`, `Instance`
and `Device` in `ash-rewrite/src/loader.rs`, and the names that are in scope in every generated
module, listed in `ash-rewrite/src/internal_prelude.rs`. It also has to satisfy what `ash` allows:
edition 2021, `no_std` with `alloc`, and the MSRV of 1.81 declared in `ash-rewrite/Cargo.toml`.

The case an update runs into is a new core version. The generator then writes `vk1_<minor>.rs` with
an `InstanceFnV1_<minor>` and a `DeviceFnV1_<minor>` table and, among others,

```rust
impl crate::Device {
    pub fn fp_v1_<minor>(&self) -> &crate::DeviceFnV1_<minor> {
        &self.device_fn_v1_<minor>
    }
}
```

The `Device` struct in `loader.rs` has no such field, and `crate::DeviceFnV1_<minor>` is not
re-exported, so `ash` fails with `E0609` and `E0425`. Extend `loader.rs` like the existing
versions do: re-export the tables, add the fields, load them where the other versions are loaded
(`Entry::from_static_fn`, `Instance::load_with`, `Device::load_with`) and accept them in the
`from_parts` constructors.

A helper that new wrappers need belongs in the hand-written part as well, like
`read_into_uninitialized_vector`.

## Reference

### Where an item ends up

`Items::collect` in `analysis/src/item.rs` walks the `<feature>` elements of `vk.xml` in document
order, then its `<extension>` elements in document order (only those with `vulkan` in
`supported`), and then the same for `video.xml`. For every type, command, constant and macro named
in a `<require>` block it records the location: a core version or an extension. The first location
is the primary location of the item (`RequiredBy::primary_location`).

- The definition of an item goes to the module of its primary location: the struct, enum, flags,
  handle, alias, constant or `PFN_` type.
- An enumerator or flag bit goes to the module of the version or extension that first requires it,
  as a `pub const` in an `impl` block.
- A command is generated into the module of every location that requires it
  (`OutputLocation::all_of` in `loader::generate_code`): each gets the table field, the loader and
  the wrapper methods.

An extension whose content is promoted to core therefore ends up with a small module:
`khr/shader_draw_parameters.rs` only contains `SPEC_VERSION` and `NAME`, because Vulkan 1.1
requires everything else. An extension with promoted commands keeps a table and wrappers of its
own next to the constants it still defines, like `khr/copy_commands2.rs`.

Anything that no feature and no supported extension requires is dropped while the items are
collected and never reaches the generator.

### Naming rules

The mapping lives in the `RustTokens` implementation of `Context` in
`generator-rewrite/src/lib.rs` and in the name types of `analysis/src/name.rs`.

| Registry | Rust | Decided by |
| --- | --- | --- |
| `VkSwapchainCreateInfoKHR` | `vk::SwapchainCreateInfoKHR` | `TypeName::prefix_stripped` |
| `vkCreateSwapchainKHR` | `create_swapchain`: the wrapper method and the field of the table | `CommandName::prefix_and_tag_stripped` |
| member `pApplicationName` | field `p_application_name`, builder method `application_name()` | `Context::variable_token`, `strip_leading_p` |
| parameter `pCreateInfo` | wrapper parameter `create_info` | `param_ident`, `generator-rewrite/src/loader.rs` |
| `VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR` | `vk::StructureType::SWAPCHAIN_CREATE_INFO_KHR` | `Context::enumerator_tokens` |
| `VK_SWAPCHAIN_CREATE_SPLIT_INSTANCE_BIND_REGIONS_BIT_KHR` | `vk::SwapchainCreateFlagBitsKHR::SPLIT_INSTANCE_BIND_REGIONS` | `Context::enumerator_tokens` |
| `VK_UUID_SIZE` | `vk::UUID_SIZE` | `ConstantName::prefix_stripped` |
| `VK_KHR_SWAPCHAIN_SPEC_VERSION` | `khr::swapchain::SPEC_VERSION`, re-exported as `vk::KHR_SWAPCHAIN_SPEC_VERSION` | `item/constant.rs` |
| `VK_KHR_swapchain` | `khr::swapchain::NAME` | `item/constant.rs` |

- Type names lose the `Vk` prefix (`StdVideo` in `video.xml`) and keep the vendor tag.
- Command names lose the `vk` prefix and the trailing tag and are converted to snake case.
- Builder methods and wrapper parameters lose their leading `p`s. A name that is not a valid
  identifier gets a leading underscore, and `type` becomes `ty` (`escape_ident`).
- Enumerators lose the prefix derived from their enum type, and every `_BIT` in what remains.
  For `VkResult` the prefix is `VK_`, so `VK_ERROR_OUT_OF_DATE_KHR` stays recognisable as
  `vk::Result::ERROR_OUT_OF_DATE_KHR`. The vendor tag is only removed from an enumerator when the
  enum type carries the same tag: `VkSwapchainCreateFlagBitsKHR` → `SPLIT_INSTANCE_BIND_REGIONS`,
  but `vk::StructureType::SWAPCHAIN_CREATE_INFO_KHR` keeps it. A name that starts with a digit gets
  `TYPE_` in front of it, for example `vk::ImageType::TYPE_1D` and `vk::SampleCountFlags::TYPE_8`.
  The prefix is computed from the type name, so an enumerator that does not match it makes the
  generator panic.
- Only `#define`s with `VERSION` in their name are generated, as constants and `const fn`s in
  `vk1_0.rs`: `vk::HEADER_VERSION`, `vk::make_api_version`, `vk::version_major`, …
- Extensions marked `provisional="true"` in `vk.xml` are generated behind the `provisional` cargo
  feature of `ash` (`ash-rewrite/Cargo.toml`). The module of the extension starts with
  `#![cfg(feature = "provisional")]`, and whatever refers to a provisional item from another
  module is guarded the same way: the re-exports in `vk.rs`, the `Extends` implementations for
  provisional structs, and the `Debug` arms of enums and flags. CI builds and tests with and
  without the feature.

### Function wrappers

`loader::generate_code` in `generator-rewrite/src/loader.rs` generates, for every command and
every module it belongs to, a field in a function-pointer table (typed `vk::PFN_<command>`, named
like the wrapper), the table's `load`, and wrapper methods on a loader. `load` takes a
`FnMut(&CStr) -> *const c_void`, asks it for every command by name, and uses a stub that panics
with `unable to load <command>` when it gets a null pointer.

`FunctionType::of_command` picks the level:

| Level | Decided by | Table of a core version, and the field of the loader that holds it | Table of an extension | Wrappers are implemented on |
| --- | --- | --- | --- | --- |
| `Static` | the name `vkGetInstanceProcAddr` | `StaticFn`, `static_fn` | – | `crate::Entry` |
| `Entry` | a first parameter that is none of the handles below | `EntryFnV1_<minor>`, `entry_fn_1_<minor>` | `EntryFn` | `crate::Entry`; for an extension only the table exists |
| `Instance` | a first `VkInstance` or `VkPhysicalDevice`, or the name `vkGetDeviceProcAddr` | `InstanceFnV1_<minor>`, `instance_fn_1_<minor>` | `InstanceFn` | `crate::Instance`, or the `Instance` of the extension |
| `Device` | a first `VkDevice`, `VkCommandBuffer` or `VkQueue` | `DeviceFnV1_<minor>`, `device_fn_1_<minor>` | `DeviceFn` | `crate::Device`, or the `Device` of the extension |

A core version only gets a table for a level if it requires a command of that level. That gives
`EntryFnV1_0`, `EntryFnV1_1`, `InstanceFnV1_0`, `InstanceFnV1_1`, `InstanceFnV1_3` and
`DeviceFnV1_0` to `DeviceFnV1_4` today. These tables are fields of the hand-written loaders in
`ash-rewrite/src/loader.rs`, which re-exports them at the crate root; the generated `fp_v1_<minor>`
methods return them.

For an extension the generator also writes the loader:

```rust
pub struct Device {                    // `Instance` likewise, with `handle: vk::Instance`
    pub(crate) fp: DeviceFn,
    pub(crate) handle: vk::Device,
}

impl Device {
    pub fn load(instance: &crate::Instance, device: &crate::Device) -> Self;
    pub fn fp(&self) -> &DeviceFn;
    pub fn device(&self) -> vk::Device;
    // the wrapper methods
}
```

`Device::load` gets the pointers through `instance.get_device_proc_addr`.
`Instance::load(entry: &crate::Entry, instance: &crate::Instance)` goes through
`entry.get_instance_proc_addr`, and its accessor is `instance()`.

An extension command with none of the handles as its first parameter falls into the `Entry` level
and gets neither a loader nor a wrapper. `vkGetExternalComputeQueueDataNV` is the one command in
the current registry that this happens to: it is only reachable through
`nv::external_compute_queue::EntryFn`.

A generated wrapper is an `unsafe fn` taking `&self` first. A `VkResult` return value becomes
`VkResult<T>`, a returned `VkBool32` becomes `bool`, and a `VkInstance` or `VkDevice` parameter is
dropped: the handle of the loader is passed instead. The remaining parameters are mapped by
`WrapperCallArg::new`:

| Parameter | Wrapper parameter |
| --- | --- |
| the count of an array (other than `UntaggedArray`), the object type of a handle | omitted; passed as the length of the slice, or as `T::TYPE` |
| `const T*` without a length, `T` not opaque | `&T` |
| optional `const T*` | `Option<&T>` |
| `const T*` with a length | `&[T]`; `const void*` with a length becomes `&[u8]` |
| `const char*` with `len="null-terminated"` | `Option<&CStr>` |
| a `VkBool32` by value | `bool` |
| a handle with an `objecttype` parameter | `T: Handle`; the wrapper becomes generic |
| anything else | unchanged |

#### Output parameters

`WrapperOutput::list` treats every non-`const` pointer parameter as an output, unless it gives the
length of another parameter or points to something opaque (`void`, or a platform type defined as
`void`) without being an array. Those are passed through unchanged. `wrapper` then generates a
wrapper for a command with no output or with exactly one output of these kinds
(`WrapperOutputKind`):

| Kind | Registry shape | Wrapper |
| --- | --- | --- |
| `UntaggedSingle` | `T*` out, `T` without `pNext` | Returns `T`, or `VkResult<T>`; `bool` for a `VkBool32`. `create_fence` |
| `UntaggedArray` | an array whose count is a value parameter that no input array shares | The count stays a parameter. Returns a `Vec<T>` of `count` elements, or `VkResult<Vec<T>>`. |
| `UntaggedArrayWithInput` | an array whose count is also the count of an input array | Returns `Result<Vec<T>, (Vec<T>, vk::Result)>`: on failure the vector, filled as far as Vulkan got, is returned with the error. `create_graphics_pipelines` |
| `UntaggedDynamicArray` | an array with a `count*` in/out parameter, queried in two calls | Returns `VkResult<Vec<T>>` (`Vec<T>` for a command without `VkResult`), calling twice through `read_into_uninitialized_vector`. `get_swapchain_images` |
| `TaggedSingle` | `T*` out, `T` is a struct with `pNext` | Takes `&mut T<'_>`, so the caller owns the value and its pointer chain. `get_physical_device_properties2` |
| `TaggedArray` | an array of such structs whose count is a value parameter | Takes `&mut [T<'_>]`. |
| `TaggedDynamicArray` | an array of such structs with a `count*` parameter | Two methods: `<name>_len()` returns `VkResult<usize>`, and `<name>` takes a `&mut [T<'_>]` of that length. `get_physical_device_fragment_shading_rates` |

A command with two outputs is not generated and reported as `Unhandled output`.

### Overriding generated code

Everything that is decided by hand is in `generator-rewrite/rules/builder.rs` for setters of
structs and `generator-rewrite/rules/wrapper.rs` for function wrappers. Both files are parsed by
`generator-rewrite/src/rules.rs`.

```rust
// rules/builder.rs
impl VkShaderModuleCreateInfo {
    #[skip]
    fn codeSize();

    #[replace]
    fn pCode(mut self, code: &'a [u32]) -> Self {
        self.code_size = code.len() * 4;
        self.p_code = code.as_ptr();
        self
    }
}
```

What both files have in common:

- Names are the names of `vk.xml`: `VkShaderModuleCreateInfo`, `pCode`, `vkGetFenceStatus`. The
  generator renames the result, so the methods above are `p_code` and `get_fence_status`.
- Other attributes and doc comments of a rule are emitted as they are, in front of the method.
  Doctests in rules end up in the crate and run with `cargo test --workspace --doc`.
- The body is pasted into the generated module. It may use what every generated module has in
  scope (`ash-rewrite/src/internal_prelude.rs`: `MaybeUninit`, `ptr`, `mem`, `transmute`, `CStr`,
  `VkResult`, `read_into_uninitialized_vector`, `vk`, …) and what the signature of the rule
  brings in.

`builder.rs` contains `impl` blocks, one function per member that needs a rule:

- `#[keep] fn <member>();` generates the usual setter although the member gives the length of
  another member or the type of an object handle. Without a rule, such members get no setter
  because the setter of the array or handle sets them.
- `#[skip] fn <member>();` generates no setter.
- `#[replace]` or `#[replace(<name>)]` on a function with a body uses that function instead of the
  generated setter. Generic parameters are allowed. Two `#[replace]` functions for one member give
  two methods; any other duplicate is a `rule already exists` panic.
- `sType` and `pNext` never get a setter; pointer chains are built with `push` and `extend`.
- A setter of a rule is `unsafe fn` only if the rule is declared `unsafe fn`.

`wrapper.rs` contains free functions, each the complete signature and body of a method:

```rust
// rules/wrapper.rs
fn vkGetFenceStatus(&self, fence: vk::Fence) -> VkResult<bool> {
    let err_code = (self.__table.get_fence_status)(self.handle(), fence);
    match err_code {
        vk::Result::SUCCESS => Ok(true),
        vk::Result::NOT_READY => Ok(false),
        _ => Err(err_code),
    }
}
```

- The rule replaces the generated wrapper of the command in every module the command belongs to,
  core versions and extensions alike. The example ends up in `impl crate::Device` in `vk1_0.rs`
  with `self.__table` replaced by `self.device_fn_1_0`.
- Call the function pointer through `self.__table`, because the field that holds the table differs
  between the modules. The handle is the field `self.handle` on `crate::Instance`, `crate::Device`
  and the loaders of the extensions; their accessor methods differ (`handle()` on the loaders of
  the core, `device()` and `instance()` on those of the extensions).
- The method is named like the generated one, `get_fence_status`, unless the rule has
  `#[name(<identifier>)]`. Several rules for one command give several methods; that is how
  `vkEnumerateInstanceVersion` gets both `enumerate_instance_version` and
  `try_enumerate_instance_version`.
- Write the rule for the command that the registry declares, not for an alias: a rule named after
  an alias is never used, and neither is a rule for a command or member that does not exist.
- Wrapper rules are always `unsafe fn`.
- Doc comments must resolve in every module the rule is generated into. There an unqualified
  `Instance` or `Device` is the handle type of `vk`, so qualify the loader types with `crate::`.

### Platform types

The types that Vulkan defines outside of the registry (`xcb_window_t`, `HWND`, `MTLDevice_id`, …)
are not taken from `vk.xml`. `analysis/src/platform-types.xml` lists them in the same markup as
the `<types>` of `vk.xml`; `PLATFORM_TYPES` in `analysis/src/platform_types.rs` parses it, and
`generator-rewrite/src/platform_types.rs` emits one `pub type` per entry into
`generated/platform_types.rs`, re-exported by `vk`. The Rust name is the registry name, unchanged.
Some of them are declared in `vk.xml` as well (`IOSurfaceRef`, the `MTL*_id` types); the table takes
precedence over those declarations.

When a new external type appears in `vk.xml`, the generator panics with `unknown type "…"` as soon
as a required struct, command or function pointer uses it. Add a `<type>` element for it to
`platform-types.xml`, following the header that defines it:

```xml
<type>typedef <type>void</type> <name>CAMetalLayer</name>;</type>
<type>typedef const <type>uint16_t</type>* <name>LPCWSTR</name>;</type>
```

The base type must be one of the C types that `CPrimaryType::from_str` in `analysis/src/decl.rs`
knows (`void`, `char`, `int`, `unsigned long`, `float`, `double`, the `<bits>_t` integers,
`size_t`, `ssize_t`); a pointer is written with a `*`.

`VkInternalObjectNV` is in the list too, because no extension requires it and the registry would
drop it otherwise.

### Code map

| File | Contents |
| --- | --- |
| `analysis/src/lib.rs` | `Analysis`, `AnalysisResult`, `Library`: read the two registry files and run the pipeline. |
| `analysis/src/xml.rs` | `Registry::from_node`: turn the XML tree into a `xml::Registry`, one struct per kind of element; filters by `api` and `supported`. |
| `analysis/src/xml/cdecl.rs` | Tokenizer and parser for the C declarations embedded in the XML (`CDecl`, `CType`). |
| `analysis/src/xml/cexpr.rs` | Tokenizer for the C expressions of enum values, constants and macros. |
| `analysis/src/xml/depends.rs` | Parser for `depends` attributes. |
| `analysis/src/item.rs`, `analysis/src/item/` | `Items::collect`, the resolved item types, `RequiredBy` and `RequireLocation`. |
| `analysis/src/decl.rs` | `Ty`, a resolved C type: registry type, function pointer type, C type, platform type, pointer, array. |
| `analysis/src/name.rs` | Newtypes for the registry names and their prefix and tag helpers. |
| `analysis/src/lifetime_propagation.rs` | Which types get a lifetime parameter. |
| `analysis/src/platform_types.rs`, `analysis/src/platform-types.xml` | The external platform types. |
| `analysis/src/rust.rs` | The `RustTokens` trait and the conversion of types to tokens (feature `rust`, on by default). |
| `generator-rewrite/src/lib.rs` | `generate`, `Context` with the naming rules, helpers for doc comments and identifiers, the `Function` type shared by the rules and the wrapper generator. |
| `generator-rewrite/src/item.rs`, `generator-rewrite/src/item/` | The `Code` trait and one file per kind of item. |
| `generator-rewrite/src/loader.rs` | Tables, loaders, wrappers. |
| `generator-rewrite/src/output.rs` | `OutputLocation`, `GlobExport`, `CodeMap`, `OutputContext`, and `CodeMap::write`. |
| `generator-rewrite/src/output/vfs.rs` | Formatting with prettyplease, and syncing the files to disk. |
| `generator-rewrite/src/rules.rs` | Parse `rules/*.rs` into `BuilderRules` and `WrapperRules`. |
| `generator-rewrite/src/platform_types.rs` | Generate `platform_types.rs`. |
| `ash-rewrite/src/internal_prelude.rs` | What a generated module may use unqualified. |

How the pieces fit together:

- An item emits its definition at `OutputLocation::primary_of(required_by, GlobExport::Yes)`; the
  loader uses `OutputLocation::all_of(required_by, GlobExport::No)`. `CodeMap` collects tokens
  per `OutputLocation`, and `GlobExport` decides whether they go into the `items` module of a
  file (`Yes`) or next to it (`No`). `emit_reexport` is only allowed with `GlobExport::No`.
- The order of everything follows the registry: the item collections are `IndexMap`s and the
  locations of an item are kept in order. That is what makes the output deterministic.
- `analysis` keeps names as `&'static str` and leaks the registry text and the item collections
  (`Box::leak`) instead of threading a lifetime through the model.
- Both tooling crates use edition 2024. `analysis` has tests that parse the real registry, so
  `cargo test -p analysis` needs the submodule.

[attention]: #when-the-generator-needs-attention

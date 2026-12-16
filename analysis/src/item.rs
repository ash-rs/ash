pub mod alias;
pub mod basetype;
pub mod bitmask;
pub mod cmacro;
pub mod constant;
pub mod enum_;
pub mod function;
pub mod handle;
pub mod struct_;

use crate::{
    AnalysisResult, Library, LibraryName,
    item::{
        alias::{CommandAlias, TypeAlias},
        basetype::BaseType,
        bitmask::BitMask,
        cmacro::CMacro,
        constant::Constant,
        enum_::Enum,
        function::{Command, FuncPointer},
        handle::Handle,
        struct_::{Struct, Union},
    },
    name::{CMacroName, CommandName, ConstantName, ExtensionName, FuncPointerName, TypeName},
    xml::{self, Require, RequireCommand, RequireConstant, RequireType},
};
use indexmap::IndexMap;
use std::{
    collections::{HashMap, hash_map},
    iter,
};
use tinyvec::{ArrayVec, array_vec};
use tracing::debug;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RequiredBy {
    pub library: LibraryName,
    pub locations: ArrayVec<[RequireLocation; 4]>,
}

impl RequiredBy {
    pub fn primary_location(&self) -> RequireLocation {
        self.locations[0]
    }

    pub fn merge(&mut self, other: RequiredBy) {
        assert_eq!(self.library, other.library);
        for location in &other.locations {
            if !self.locations.contains(location) {
                self.locations.push(*location);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RequireLocation {
    Core { major: u32, minor: u32 },
    Extension { name: ExtensionName },
}

impl RequireLocation {
    pub fn is_provisional(&self, analysis_result: &AnalysisResult) -> bool {
        matches!(
            self,
            RequireLocation::Extension { name }
                if analysis_result.is_extension_provisional(*name)
        )
    }

    pub fn original_name(&self) -> String {
        match self {
            RequireLocation::Core { major, minor } => format!("VK_VERSION_{major}_{minor}"),
            RequireLocation::Extension { name } => name.original().into(),
        }
    }
}

impl Default for RequireLocation {
    fn default() -> Self {
        RequireLocation::Core { major: 1, minor: 0 }
    }
}

#[derive(Default)]
pub(crate) struct RequireMap {
    pub ty: HashMap<TypeName, RequiredBy>,
    pub func_pointer: HashMap<FuncPointerName, RequiredBy>,
    pub command: HashMap<CommandName, RequiredBy>,
    pub constant: HashMap<ConstantName, RequiredBy>,
    pub c_macro: HashMap<CMacroName, RequiredBy>,
}

/// The commands and C macros that features and extensions deprecate, mapped to the fragment of
/// the specification that explains why.
#[derive(Default, Debug)]
pub struct Deprecations {
    pub commands: HashMap<CommandName, &'static str>,
    pub c_macros: HashMap<CMacroName, &'static str>,
}

impl Deprecations {
    fn collect(libraries: &[&Library]) -> Deprecations {
        let mut deprecations = Deprecations::default();

        for library in libraries {
            let deprecates = (library.xml.features.iter())
                .map(|feature| &feature.deprecates)
                .chain((library.xml.extensions.iter()).map(|extension| &extension.deprecates));

            for deprecate in deprecates.flatten() {
                // Types are deprecated as well, but ash doesn't annotate those.
                for ty in &deprecate.types {
                    if let RequireType::CMacro(name) = ty {
                        deprecations
                            .c_macros
                            .insert(*name, deprecate.explanationlink);
                    }
                }

                for name in &deprecate.commands {
                    deprecations
                        .commands
                        .insert(*name, deprecate.explanationlink);
                }
            }
        }

        deprecations
    }
}

trait NamedType {
    fn name(&self) -> TypeName;
}

#[derive(Debug)]
pub enum TypeItem {
    Alias(TypeAlias),
    Struct(Struct),
    Union(Union),
    Enum(Enum),
    BitMask(BitMask),
    BitMaskBits { bitmask_name: TypeName },
    BaseType(BaseType),
    Handle(Handle),
}

impl TypeItem {
    pub fn required_by(&self, items: &Items) -> RequiredBy {
        match self {
            TypeItem::Alias(item) => item.required_by,
            TypeItem::Struct(item) => item.required_by,
            TypeItem::Union(item) => item.required_by,
            TypeItem::Enum(item) => item.required_by,
            TypeItem::BitMask(item) => item.required_by,
            TypeItem::BitMaskBits { bitmask_name } => {
                let TypeItem::BitMask(bitmask) = &items.types[bitmask_name] else {
                    unreachable!()
                };

                bitmask.required_by
            }
            TypeItem::BaseType(item) => item.required_by,
            TypeItem::Handle(item) => item.required_by,
        }
    }
}

#[derive(Debug)]
pub enum CommandItem {
    Alias(CommandAlias),
    Command(Command),
}

#[derive(Default, Debug)]
pub struct Items {
    pub types: IndexMap<TypeName, TypeItem>,
    pub func_pointers: IndexMap<FuncPointerName, FuncPointer>,
    pub commands: IndexMap<CommandName, CommandItem>,
    pub constants: IndexMap<ConstantName, Constant>,
    pub cmacros: IndexMap<CMacroName, CMacro>,
}

impl Items {
    pub fn collect(libraries: &[&Library]) -> Items {
        debug!("collecting items");
        let mut items = Items::default();

        let mut require_map = RequireMap::default();

        iter_requires(libraries, |library, location, require| {
            fn extend<T>(
                entry: hash_map::Entry<T, RequiredBy>,
                library: LibraryName,
                location: RequireLocation,
            ) {
                let required_by = entry.or_insert_with(|| RequiredBy {
                    library,
                    locations: ArrayVec::new(),
                });

                required_by.locations.push(location);
            }

            for require_type in &require.types {
                match require_type {
                    RequireType::Type(name) => {
                        extend(require_map.ty.entry(*name), library, location);
                    }
                    RequireType::CMacro(name) => {
                        extend(require_map.c_macro.entry(*name), library, location);
                    }
                    RequireType::FuncPointer(name) => {
                        extend(require_map.func_pointer.entry(*name), library, location);
                    }
                    // This could be used to detect platform types, but unfortunately it doesn't
                    // cover all of them, so we just ignore those because they aren't useful.
                    RequireType::External(_name) => (),
                }
            }

            for RequireConstant { name, .. } in &require.constants {
                extend(require_map.constant.entry(*name), library, location);
            }

            for RequireCommand { name } in &require.commands {
                extend(require_map.command.entry(*name), library, location);
            }
        });

        let deprecations = Deprecations::collect(libraries);

        let bitmask_bits_map: HashMap<TypeName, &xml::BitMaskBits> = (libraries.iter())
            .flat_map(|library| (library.xml.bitmask_bits.iter()).map(|item| (item.name, item)))
            .collect();

        for library in libraries {
            items.collect_type(
                &library.xml.structs,
                |xml| Struct::new(&require_map, xml),
                TypeItem::Struct,
            );

            items.collect_type(
                &library.xml.struct_aliases,
                |xml| TypeAlias::new(&require_map, xml),
                TypeItem::Alias,
            );

            items.collect_type(
                &library.xml.unions,
                |xml| Union::new(&require_map, xml),
                TypeItem::Union,
            );

            items.collect_type(
                &library.xml.enums,
                |xml| Enum::new(&require_map, xml),
                TypeItem::Enum,
            );

            items.collect_type(
                &library.xml.enum_aliases,
                |xml| TypeAlias::new(&require_map, xml),
                TypeItem::Alias,
            );

            (items.types).extend(library.xml.bitmasks.iter().flat_map(|xml| {
                let mut bits_name_emitted = false;
                let mut bitmask = BitMask::new(&require_map, &bitmask_bits_map, xml);
                iter::from_fn(move || {
                    if !bits_name_emitted
                        && let Some(bitmask) = &bitmask
                        && let Some(bits_name) = bitmask.bits_name
                    {
                        bits_name_emitted = true;
                        let bitmask_name = bitmask.name();
                        return Some((bits_name, TypeItem::BitMaskBits { bitmask_name }));
                    }

                    bitmask.take().map(|ty| (ty.name(), TypeItem::BitMask(ty)))
                })
            }));

            items.collect_type(
                &library.xml.bitmask_aliases,
                |xml| TypeAlias::new(&require_map, xml),
                TypeItem::Alias,
            );

            items.collect_type(
                &library.xml.basetypes,
                |xml| BaseType::new(&require_map, xml),
                TypeItem::BaseType,
            );

            items.collect_type(
                &library.xml.handles,
                |xml| Handle::new(&require_map, xml),
                TypeItem::Handle,
            );

            items.collect_type(
                &library.xml.handle_aliases,
                |xml| TypeAlias::new(&require_map, xml),
                TypeItem::Alias,
            );

            items.func_pointers.extend(
                (library.xml.func_pointers.iter())
                    .filter_map(|xml| FuncPointer::new(&require_map, xml))
                    .map(|ty| (ty.name, ty)),
            );

            items.constants.extend(
                (library.xml.constants.iter())
                    .filter_map(|xml| Constant::from_base_constant(&require_map, xml))
                    .map(|ty| (ty.name, ty)),
            );

            items.cmacros.extend(
                (library.xml.cmacros.iter())
                    .filter_map(|xml| CMacro::new(&require_map, &deprecations, xml))
                    .map(|ty| (ty.name, ty)),
            );

            items.commands.extend(
                (library.xml.commands.iter())
                    .filter_map(|xml| Command::new(&require_map, &deprecations, xml))
                    .map(|cmd| (cmd.name, CommandItem::Command(cmd))),
            );

            items.commands.extend(
                (library.xml.command_aliases.iter())
                    .filter_map(|xml| CommandAlias::new(&require_map, xml))
                    .map(|cmd| (cmd.name, CommandItem::Alias(cmd))),
            );
        }

        iter_requires(libraries, |library, location, require| {
            let required_by = RequiredBy {
                library,
                locations: array_vec!([RequireLocation; _] => location),
            };

            for enumerator in &require.enumerators {
                match &mut items.types[&enumerator.extends] {
                    &mut TypeItem::BitMaskBits { bitmask_name } => {
                        let TypeItem::BitMask(bitmask) = &mut items.types[&bitmask_name] else {
                            unreachable!()
                        };

                        bitmask.extend(
                            required_by,
                            iter::once((enumerator.name, &enumerator.value, enumerator.deprecated)),
                        );
                    }
                    TypeItem::Enum(enum_) => {
                        enum_.extend(required_by, iter::once(enumerator));
                    }
                    _ => unreachable!(),
                }
            }

            for constant in &require.constants {
                if let Some(constant) = Constant::from_require(required_by, constant) {
                    items.constants.insert(constant.name, constant);
                }
            }
        });

        items
    }

    fn collect_type<'a, X: 'a, T: NamedType>(
        &mut self,
        xml_src: impl IntoIterator<Item = &'a X>,
        construct: impl FnMut(&X) -> Option<T>,
        en: impl Fn(T) -> TypeItem,
    ) {
        self.types.extend(
            xml_src
                .into_iter()
                .filter_map(construct)
                .map(|ty| (ty.name(), en(ty))),
        )
    }
}

fn iter_requires(
    libraries: &[&Library],
    mut f: impl FnMut(LibraryName, RequireLocation, &Require),
) {
    for library in libraries {
        for feature in &library.xml.features {
            let location = RequireLocation::Core {
                major: feature.version.major,
                minor: feature.version.minor,
            };

            for require in &feature.requires {
                f(library.name(), location, require);
            }
        }

        for extension in &library.xml.extensions {
            let location = RequireLocation::Extension {
                name: extension.name,
            };

            for require in &extension.requires {
                f(library.name(), location, require);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CommandItem, Items, TypeItem};
    use crate::{
        Analysis,
        item::struct_::{Member, RegularMember},
        name::{CMacroName, CommandName, TypeName},
        xml::Deprecated,
    };

    #[test]
    fn deprecations() {
        let analysis = Analysis::new("../generator-rewrite/Vulkan-Headers");
        let Items {
            commands,
            cmacros,
            types,
            ..
        } = &analysis.result().items;

        let CommandItem::Command(set_event) = &commands[&CommandName::new("vkCmdSetEvent")] else {
            unreachable!()
        };
        assert_eq!(set_event.deprecated, Some("deprecation-sync2"));

        assert_eq!(
            cmacros[&CMacroName::new("VK_MAKE_VERSION")].deprecated,
            Some("legacy-version-macros")
        );

        let TypeItem::Struct(device_create_info) = &types[&TypeName::new("VkDeviceCreateInfo")]
        else {
            unreachable!()
        };
        let deprecated = device_create_info
            .members
            .iter()
            .filter_map(|member| match member {
                Member::Regular(RegularMember {
                    decl, deprecated, ..
                }) => deprecated.map(|deprecated| (decl.name.original(), deprecated)),
                Member::Bitfield(_) => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            deprecated,
            [
                ("enabledLayerCount", Deprecated::Unused),
                ("ppEnabledLayerNames", Deprecated::Unused),
            ]
        );
    }
}

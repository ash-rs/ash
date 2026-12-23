use crate::{
    decl::{CPrimaryType, Decl, Ty},
    item::{
        TypeItem,
        struct_::{Member, RegularMember},
    },
    name::TypeName,
};
use indexmap::IndexMap;
use std::collections::HashMap;

#[derive(Debug, PartialEq, Eq, Clone, Copy, PartialOrd, Ord)]
pub enum Comparability {
    Uncomparable,
    /// [`std::cmp::PartialEq`]
    Comparable,
    /// [`std::cmp::PartialEq`] + [`std::cmp::Eq`] + [`std::hash::Hash`]
    Reflexive,
}

pub fn run(types: &IndexMap<TypeName, TypeItem>) -> HashMap<TypeName, Comparability> {
    let mut store = HashMap::new();
    for &type_name in types.keys() {
        determine_for_type(&mut store, types, &Ty::ApiType(type_name));
    }

    store
}

fn determine_for_type(
    store: &mut HashMap<TypeName, Comparability>,
    types: &IndexMap<TypeName, TypeItem>,
    ty: &Ty,
) -> Comparability {
    match ty {
        Ty::ApiType(type_name) => {
            if let Some(existing_result) = store.get(type_name) {
                return *existing_result;
            }

            let result = match &types[type_name] {
                TypeItem::Alias(item) => {
                    determine_for_type(store, types, &Ty::ApiType(item.target))
                }
                TypeItem::Struct(item) => item
                    .members
                    .iter()
                    .map(|member| match member {
                        Member::Regular(RegularMember {
                            decl: Decl { ty, .. },
                            ..
                        }) => determine_for_type(store, types, ty),
                        Member::Bitfield(..) => Comparability::Reflexive,
                    })
                    .min()
                    .unwrap_or(Comparability::Reflexive),
                TypeItem::Union(..) => Comparability::Uncomparable,
                _ => Comparability::Reflexive,
            };

            store.insert(*type_name, result);
            result
        }
        Ty::CPrimary(CPrimaryType::Float | CPrimaryType::Double) => Comparability::Comparable,
        Ty::CPrimary(..) => Comparability::Reflexive,
        _ => Comparability::Uncomparable,
    }
}

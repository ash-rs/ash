use crate::{
    AnalysisResult,
    item::{NamedType, RequireMap, RequiredBy, TypeItem},
    name::{EnumeratorName, TypeName},
    xml,
};
use std::iter;
use tracing::{instrument, trace};

#[derive(Debug)]
pub struct Handle {
    pub required_by: RequiredBy,
    pub name: TypeName,
    pub object_type: EnumeratorName,
    pub dispatchable: bool,
    pub parent: Option<TypeName>,
}

impl NamedType for Handle {
    fn name(&self) -> TypeName {
        self.name
    }
}

impl Handle {
    #[instrument(skip(require_map))]
    pub(crate) fn new(require_map: &RequireMap, xml: &xml::Handle) -> Option<Handle> {
        let required_by = *require_map.ty.get(&xml.name)?;
        trace!(?required_by, "constructing");

        Some(Handle {
            required_by,
            name: xml.name,
            object_type: xml.objtypeenum,
            dispatchable: match xml.ty {
                "VK_DEFINE_NON_DISPATCHABLE_HANDLE" => false,
                "VK_DEFINE_HANDLE" => true,
                unimplemented => unimplemented!("{unimplemented}"),
            },
            parent: xml.parent,
        })
    }

    /// Iterate over the parents of this handle.
    pub fn iter_parents<'a>(
        &'a self,
        analysis: &'a AnalysisResult,
    ) -> impl Iterator<Item = TypeName> + 'a {
        let mut current = self;
        iter::from_fn(move || {
            let parent_name = current.parent;
            if let Some(type_name) = parent_name
                && let TypeItem::Handle(parent) = analysis.resolve_type(type_name)
            {
                current = parent;
            }

            parent_name
        })
    }
}

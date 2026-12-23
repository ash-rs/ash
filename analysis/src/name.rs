use crate::LibraryName;

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct TypeName(&'static str);

impl TypeName {
    pub const VK_RESULT: Self = Self::new("VkResult");
    pub const VK_OBJECT_TYPE: Self = Self::new("VkObjectType");
    pub const VK_DEVICE: Self = Self::new("VkDevice");
    pub const VK_COMMAND_BUFFER: Self = Self::new("VkCommandBuffer");
    pub const VK_QUEUE: Self = Self::new("VkQueue");
    pub const VK_INSTANCE: Self = Self::new("VkInstance");
    pub const VK_PHYSICAL_DEVICE: Self = Self::new("VkPhysicalDevice");
    pub const VK_STRUCTURE_TYPE: Self = Self::new("VkStructureType");
    pub const VK_BOOL32: Self = Self::new("VkBool32");

    pub const fn new(original: &'static str) -> Self {
        Self(original)
    }

    pub const fn original(&self) -> &'static str {
        self.0
    }

    pub fn prefix_stripped(&self, library: LibraryName) -> &'static str {
        let prefix = match library {
            LibraryName::Vk => "Vk",
            LibraryName::Video => "StdVideo",
        };

        self.original().strip_prefix(prefix).unwrap()
    }

    /// Returns the name without the tag in the first element, and the tag in the second element.
    pub fn split_tag(&self) -> (&'static str, &'static str) {
        let original = self.original();
        let tag_boundary = original
            .rfind(|c: char| c.is_lowercase() || c.is_ascii_digit())
            .unwrap();
        (&original[..=tag_boundary], &original[tag_boundary + 1..])
    }
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct ConstantName(&'static str);

impl ConstantName {
    pub const fn new(original: &'static str) -> Self {
        Self(original)
    }

    pub const fn original(&self) -> &'static str {
        self.0
    }

    pub fn prefix_stripped(&self, library: LibraryName) -> &'static str {
        // TODO: make this be strip_prefix
        self.original().trim_start_matches(match library {
            LibraryName::Vk => "VK_",
            LibraryName::Video => "STD_VIDEO_",
        })
    }

    /// Returns "EXTENSION_NAME" or "SPEC_VERSION" respectively if it's at the end of this name.
    pub fn get_extension_special(&self) -> Option<&'static str> {
        ["EXTENSION_NAME", "SPEC_VERSION"]
            .iter()
            .copied()
            .find(|special| self.original().ends_with(special))
    }
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct EnumeratorName(&'static str);

impl EnumeratorName {
    pub const fn new(original: &'static str) -> Self {
        Self(original)
    }

    pub const fn original(&self) -> &'static str {
        self.0
    }
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct CMacroName(&'static str);

impl CMacroName {
    pub const fn new(original: &'static str) -> Self {
        Self(original)
    }

    pub const fn original(&self) -> &'static str {
        self.0
    }

    pub fn prefix_stripped(&self) -> &'static str {
        self.original().strip_prefix("VK_").unwrap()
    }
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct FuncPointerName(&'static str);

impl FuncPointerName {
    pub const fn new(original: &'static str) -> Self {
        Self(original)
    }

    pub const fn original(&self) -> &'static str {
        self.0
    }

    pub fn as_command_name(&self) -> CommandName {
        CommandName(self.original().strip_prefix("PFN_").unwrap())
    }
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct CommandName(&'static str);

impl CommandName {
    pub const VK_GET_INSTANCE_PROC_ADDR: Self = Self::new("vkGetInstanceProcAddr");
    pub const VK_GET_DEVICE_PROC_ADDR: Self = Self::new("vkGetDeviceProcAddr");

    pub const fn new(original: &'static str) -> Self {
        Self(original)
    }

    pub const fn original(&self) -> &'static str {
        self.0
    }

    pub fn prefix_stripped(&self) -> &'static str {
        self.original().strip_prefix("vk").unwrap()
    }

    pub fn prefix_and_tag_stripped(&self) -> &'static str {
        let prefix_stripped = self.prefix_stripped();
        let tag_boundary = prefix_stripped
            .rfind(|c: char| c.is_lowercase() || c.is_ascii_digit())
            .unwrap();
        &prefix_stripped[..=tag_boundary]
    }
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct VariableName(&'static str);

impl VariableName {
    pub const fn new(original: &'static str) -> Self {
        Self(original)
    }

    pub const fn original(&self) -> &'static str {
        self.0
    }
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy, PartialOrd, Ord)]
pub struct ExtensionName(&'static str);

impl ExtensionName {
    pub const fn new(original: &'static str) -> Self {
        Self(original)
    }

    pub const fn original(&self) -> &'static str {
        self.0
    }

    pub fn prefix_stripped(&self, library: LibraryName) -> &'static str {
        match library {
            LibraryName::Vk => self.original().strip_prefix("VK_").unwrap(),
            LibraryName::Video => self.original().strip_prefix("vulkan_video_").unwrap(),
        }
    }

    pub fn tag_and_name(&self, library: LibraryName) -> (&'static str, &'static str) {
        let prefix_stripped = self.prefix_stripped(library);
        match library {
            LibraryName::Vk => prefix_stripped.split_once('_').unwrap(),
            LibraryName::Video => ("", prefix_stripped),
        }
    }
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct PlatformTypeName(&'static str);

impl PlatformTypeName {
    pub const fn new(original: &'static str) -> Self {
        Self(original)
    }

    pub const fn original(&self) -> &'static str {
        self.0
    }
}

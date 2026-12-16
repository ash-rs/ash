//! This file describes "special cases" that are used to supplement the automatic builder generation
//! in cases where the information in the XML is not sufficient.
//!
//! - `#[keep]` = Force the generation of a function that would otherwise have been omitted
//!               because it is specified as a "len" of another member.
//! - `#[skip]` = Skip the generation of a function.
//! - `#[replace]` = Replace the arguments, return type, and content of a function.
//!
//! Note that the struct and member names must match the original ones in vk.xml,
//! the generator will adjust these on its own accord. If this is not what you want,
//! you can use `#[replace(<name override>)]`.

impl VkPipelineViewportStateCreateInfo {
    // pViewports is allowed to be empty if the viewport state is empty
    #[keep]
    fn viewportCount();

    // Must match viewportCount
    #[keep]
    fn scissorCount();
}

impl VkDescriptorSetLayoutBinding {
    // descriptorCount is settable regardless of having pImmutableSamplers
    #[keep]
    fn descriptorCount();
}

impl VkFramebufferCreateInfo {
    // No ImageView attachments when VK_FRAMEBUFFER_CREATE_IMAGELESS_BIT is set
    #[keep]
    fn attachmentCount();
}

impl VkWriteDescriptorSet {
    // descriptorCount also describes descriptor length in pNext extension structures
    // https://github.com/ash-rs/ash/issues/806
    #[keep]
    fn descriptorCount();
}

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

impl VkAccelerationStructureVersionInfoKHR {
    #[replace]
    fn pVersionData(mut self, version_data: &'a [u8; 2 * vk::UUID_SIZE as usize]) -> Self {
        self.p_version_data = version_data.as_ptr();
        self
    }
}

impl VkMicromapVersionInfoEXT {
    #[replace]
    fn pVersionData(mut self, version_data: &'a [u8; 2 * vk::UUID_SIZE as usize]) -> Self {
        self.p_version_data = version_data.as_ptr();
        self
    }
}

impl VkDebugMarkerObjectNameInfoEXT {
    #[keep]
    fn objectType();

    #[replace]
    fn object(mut self, object: u64) -> Self {
        self.object = object;
        self
    }
}

impl VkDebugMarkerObjectTagInfoEXT {
    #[keep]
    fn objectType();

    #[replace]
    fn object(mut self, object: u64) -> Self {
        self.object = object;
        self
    }
}

impl VkPipelineMultisampleStateCreateInfo {
    /// Sets `p_sample_mask` to `null` if the slice is empty. The mask will be treated as if it has all bits set to `1`.
    ///
    /// See Vulkan Manual Page for more details.
    #[replace]
    fn pSampleMask(mut self, sample_mask: &'a [SampleMask]) -> Self {
        self.p_sample_mask = if sample_mask.is_empty() {
            core::ptr::null()
        } else {
            sample_mask.as_ptr()
        };
        self
    }
}

impl VkLayerSettingEXT {
    /// Set [`Self::ty()`] to the type of `values` as well, see [`LayerSettingValue`].
    ///
    /// # Example
    ///
    /// ```
    /// # use ash::vk;
    /// let actions = [
    ///     c"VK_DBG_LAYER_ACTION_LOG_MSG".as_ptr(),
    ///     c"VK_DBG_LAYER_ACTION_BREAK_MSG".as_ptr(),
    /// ];
    /// let setting = vk::LayerSettingEXT::default()
    ///     .layer_name(c"VK_LAYER_KHRONOS_validation")
    ///     .setting_name(c"debug_action")
    ///     .ty(vk::LayerSettingTypeEXT::STRING)
    ///     .values(&actions);
    /// assert_eq!(setting.value_count, 2);
    /// ```
    // `valueCount` counts values of the type selected by `type`, not bytes, so take a slice of
    // that type instead of the generic `&[u8]`: https://github.com/ash-rs/ash/issues/985
    #[replace]
    fn pValues<T: LayerSettingValue>(mut self, values: &'a [T]) -> Self {
        self.value_count = values.len() as _;
        self.p_values = values.as_ptr().cast();
        self
    }
}

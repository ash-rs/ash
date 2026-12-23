use std::{backtrace::Backtrace, ffi::c_void};

use ash::{ext, khr, vk, TaggedStructure as _};

#[cfg(not(any(feature = "linked", feature = "loaded")))]
compile_error!("enable at least one of the `linked` or `loaded` features");

fn load_entry() -> ash::Entry {
    #[cfg(feature = "linked")]
    {
        ash::Entry::linked()
    }
    #[cfg(all(feature = "loaded", not(feature = "linked")))]
    {
        unsafe { ash::Entry::load().expect("failed to load Vulkan library") }
    }
}

fn main() {
    let entry = load_entry();

    let mut debug_info = vk::DebugUtilsMessengerCreateInfoEXT::default()
        .message_severity(
            vk::DebugUtilsMessageSeverityFlagsEXT::WARNING
                | vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
        )
        .message_type(
            vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
        )
        .pfn_user_callback(Some(debug_callback));

    // Create an instance with the instance extension `VK_EXT_debug_utils` enabled
    let instance = unsafe {
        entry
            .create_instance(
                &vk::InstanceCreateInfo::default()
                    .application_info(
                        &vk::ApplicationInfo::default()
                            .application_name(c"ash basic example")
                            .api_version(vk::make_api_version(0, 1, 3, 0)),
                    )
                    .enabled_extension_names(&[ext::debug_utils::NAME.as_ptr()])
                    .push(&mut debug_info),
                None,
            )
            .expect("failed to create Vulkan instance (is VK_EXT_debug_utils supported?)")
    };

    // Load instance-level function pointers for `VK_EXT_debug_utils` and set up a debug messenger
    // with them
    let debug_utils = ext::debug_utils::Instance::load(&entry, &instance);
    let debug_messenger = unsafe {
        debug_utils
            .create_debug_utils_messenger(&debug_info, None)
            .expect("failed to create debug utils messenger")
    };

    // Pick a Vulkan 1.3+ physical device with a queue family that supports transfer operations.
    let physical_devices = unsafe {
        instance
            .enumerate_physical_devices()
            .expect("failed to enumerate physical devices")
    };

    let (physical_device, queue_family_index) = physical_devices
        .into_iter()
        .find_map(|pdev| unsafe {
            let props = instance.get_physical_device_properties(pdev);
            if props.api_version < vk::make_api_version(0, 1, 3, 0) {
                return None;
            }

            let queue_families = instance.get_physical_device_queue_family_properties(pdev);
            // Graphics and compute queues implicitly support transfer operations. Vulkan does not
            // guarantee that such a queue is available; e.g. a device may be video-only.
            let queue_family_index = queue_families.iter().position(|qf| {
                qf.queue_flags.intersects(
                    vk::QueueFlags::TRANSFER | vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE,
                )
            })? as u32;

            Some((pdev, queue_family_index))
        })
        .expect("no Vulkan 1.3 physical device found");

    let device_props = unsafe { instance.get_physical_device_properties(physical_device) };
    let device_name = device_props
        .device_name_as_c_str()
        .unwrap_or(c"<unknown>")
        .to_string_lossy();
    println!("Using physical device: {device_name}");

    // Create logical device enabling device extension `VK_KHR_map_memory2` and device feature `synchronization2`.
    let device = unsafe {
        instance
            .create_device(
                physical_device,
                &vk::DeviceCreateInfo::default()
                    .queue_create_infos(&[vk::DeviceQueueCreateInfo::default()
                        .queue_family_index(queue_family_index)
                        .queue_priorities(&[1.0])])
                    .enabled_extension_names(&[khr::map_memory2::NAME.as_ptr()])
                    .push(
                        &mut vk::PhysicalDeviceVulkan13Features::default().synchronization2(true),
                    ),
                None,
            )
            .expect("failed to create logical device")
    };
    // Load device-level function pointers for `VK_KHR_map_memory2`
    let map_memory2 = khr::map_memory2::Device::load(&instance, &device);
    let queue = unsafe { device.get_device_queue(queue_family_index, 0) };

    // Allocate a host-visible, host-coherent buffer for `cmd_fill_buffer`.
    const ELEMENT_COUNT: usize = 64;
    const FILL_VALUE: u32 = 0xDEAD_BEEF;
    let buffer_size = (ELEMENT_COUNT * size_of::<u32>()) as vk::DeviceSize;

    let buffer = unsafe {
        device
            .create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(buffer_size)
                    .usage(vk::BufferUsageFlags::TRANSFER_DST)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )
            .expect("failed to create buffer")
    };

    let mem_reqs = unsafe { device.get_buffer_memory_requirements(buffer) };
    let mem_props = unsafe { instance.get_physical_device_memory_properties(physical_device) };
    let required_flags =
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
    let memory_type_index = (0..mem_props.memory_type_count)
        .find(|&i| {
            (mem_reqs.memory_type_bits & (1 << i)) != 0
                && mem_props.memory_types[i as usize]
                    .property_flags
                    .contains(required_flags)
        })
        .expect("no suitable host-visible coherent memory type found");

    let memory = unsafe {
        device
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(mem_reqs.size)
                    .memory_type_index(memory_type_index),
                None,
            )
            .expect("failed to allocate buffer memory")
    };
    unsafe {
        device
            .bind_buffer_memory(buffer, memory, 0)
            .expect("failed to bind buffer memory");
    }

    // Record a command buffer that fills the buffer and inserts a synchronization2 barrier
    // making the transfer write visible to the host.
    let command_pool = unsafe {
        device
            .create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(queue_family_index)
                    .flags(vk::CommandPoolCreateFlags::TRANSIENT),
                None,
            )
            .expect("failed to create command pool")
    };

    let command_buffer = unsafe {
        device
            .allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(command_pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )
            .expect("failed to allocate command buffer")[0]
    };

    unsafe {
        device
            .begin_command_buffer(
                command_buffer,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .expect("failed to begin command buffer");

        device.cmd_fill_buffer(command_buffer, buffer, 0, buffer_size, FILL_VALUE);

        device.cmd_pipeline_barrier2(
            command_buffer,
            &vk::DependencyInfo::default().memory_barriers(&[vk::MemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::CLEAR)
                .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::HOST)
                .dst_access_mask(vk::AccessFlags2::HOST_READ)]),
        );

        device
            .end_command_buffer(command_buffer)
            .expect("failed to end command buffer");
    }

    // Submit using synchronization2 (`queue_submit2`) and wait for completion.
    unsafe {
        device
            .queue_submit2(
                queue,
                &[vk::SubmitInfo2::default().command_buffer_infos(&[
                    vk::CommandBufferSubmitInfo::default().command_buffer(command_buffer),
                ])],
                vk::Fence::null(),
            )
            .expect("failed to submit command buffer");
        device
            .device_wait_idle()
            .expect("failed to wait for device idle");
    }

    // Map the buffer using the `VK_KHR_map_memory2` device extension and assert the GPU work completed.
    unsafe {
        let ptr = map_memory2
            .map_memory2(
                &vk::MemoryMapInfo::default()
                    .memory(memory)
                    .offset(0)
                    .size(buffer_size),
            )
            .expect("failed to map memory");
        let data = std::slice::from_raw_parts(ptr.cast::<u32>(), ELEMENT_COUNT);
        assert!(
            data.iter().all(|&word| word == FILL_VALUE),
            "buffer contents did not match expected fill value {FILL_VALUE:#X}"
        );
    }

    println!("Verified {ELEMENT_COUNT} words filled with {FILL_VALUE:#X}");

    // Clean up Vulkan objects.
    unsafe {
        device.destroy_command_pool(command_pool, None);
        device.destroy_buffer(buffer, None);
        device.free_memory(memory, None);
        device.destroy_device(None);
        debug_utils.destroy_debug_utils_messenger(debug_messenger, None);
        instance.destroy_instance(None);
    }
}

unsafe extern "system" fn debug_callback(
    severity: vk::DebugUtilsMessageSeverityFlagBitsEXT,
    ty: vk::DebugUtilsMessageTypeFlagsEXT,
    callback_data: &vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    _user_data: *mut c_void,
) -> vk::Bool32 {
    let message = callback_data
        .message_as_c_str()
        .unwrap_or(c"<empty>")
        .to_string_lossy();
    eprintln!("[Vulkan {severity:?} | {ty:?}] {message}");
    if severity >= vk::DebugUtilsMessageSeverityFlagBitsEXT::WARNING {
        // Profoundly useful for tracing validation errors
        eprintln!("{}", Backtrace::force_capture());
    }
    vk::FALSE
}

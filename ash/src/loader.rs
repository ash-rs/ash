pub use crate::vk1_0::StaticFn;
use crate::Handle as _;

pub use crate::vk1_0::EntryFnV1_0;
pub use crate::vk1_1::EntryFnV1_1;

pub use crate::vk1_0::InstanceFnV1_0;
pub use crate::vk1_1::InstanceFnV1_1;
pub use crate::vk1_3::InstanceFnV1_3;

pub use crate::vk1_0::DeviceFnV1_0;
pub use crate::vk1_1::DeviceFnV1_1;
pub use crate::vk1_2::DeviceFnV1_2;
pub use crate::vk1_3::DeviceFnV1_3;
pub use crate::vk1_4::DeviceFnV1_4;

#[cfg(feature = "loaded")]
use libloading::Library;

#[cfg(feature = "loaded")]
pub use self::loaded::*;

#[cfg(feature = "loaded")]
mod loaded {
    use super::*;
    use core::fmt;

    /// An error indicating that function loading failed.
    #[derive(Debug)]
    #[cfg_attr(docsrs, doc(cfg(feature = "loaded")))]
    pub enum LoadingError {
        LibraryLoadFailure(libloading::Error),
        MissingEntryPoint(MissingEntryPoint),
    }

    impl fmt::Display for LoadingError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::LibraryLoadFailure(err) => fmt::Display::fmt(err, f),
                Self::MissingEntryPoint(err) => fmt::Display::fmt(err, f),
            }
        }
    }

    impl core::error::Error for LoadingError {
        fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
            Some(match self {
                Self::LibraryLoadFailure(err) => err,
                Self::MissingEntryPoint(err) => err,
            })
        }
    }

    impl From<MissingEntryPoint> for LoadingError {
        fn from(err: MissingEntryPoint) -> Self {
            Self::MissingEntryPoint(err)
        }
    }
}

use crate::vk;
use core::{ffi, fmt, mem};

fn dummy_load_fn(_name: &ffi::CStr) -> *const ffi::c_void {
    core::ptr::null()
}

/// Core entry-level loader.
///
/// Provides high-level function wrappers.
#[derive(Clone)]
pub struct Entry {
    pub(crate) static_fn: crate::StaticFn,
    pub(crate) entry_fn_1_0: crate::EntryFnV1_0,
    pub(crate) entry_fn_1_1: crate::EntryFnV1_1,
    #[cfg(feature = "loaded")]
    _lib_guard: Option<alloc::sync::Arc<Library>>,
}

impl Entry {
    /// Load default Vulkan library for the current platform.
    ///
    /// Prefer this over [`linked()`][Self::linked()] when your application can gracefully handle
    /// environments that lack Vulkan support, and when the build environment might not have Vulkan
    /// development packages installed (e.g. the Vulkan SDK, or Ubuntu's `libvulkan-dev`).
    ///
    /// # Safety
    ///
    /// `dlopen`ing native libraries is inherently unsafe. The safety guidelines
    /// for [`Library::new()`] and [`Library::get()`] apply here.
    ///
    /// No Vulkan functions loaded directly or indirectly from this [`Entry`]
    /// may be called after it is [dropped][drop()].
    #[cfg(feature = "loaded")]
    #[cfg_attr(docsrs, doc(cfg(feature = "loaded")))]
    pub unsafe fn load() -> Result<Self, LoadingError> {
        #[cfg(windows)]
        const LIB_PATH: &str = "vulkan-1.dll";

        #[cfg(all(
            unix,
            not(any(
                target_os = "macos",
                target_os = "ios",
                target_os = "android",
                target_os = "fuchsia",
                target_env = "ohos"
            ))
        ))]
        const LIB_PATH: &str = "libvulkan.so.1";

        #[cfg(any(target_os = "android", target_os = "fuchsia", target_env = "ohos"))]
        const LIB_PATH: &str = "libvulkan.so";

        #[cfg(any(target_os = "macos", target_os = "ios"))]
        const LIB_PATH: &str = "libvulkan.dylib";

        unsafe { Self::load_from(LIB_PATH) }
    }

    /// Load entry points from a Vulkan loader linked at compile time.
    ///
    /// Compared to [`load()`][Self::load()], this is infallible, but requires that the build
    /// environment have Vulkan development packages installed (e.g. the Vulkan SDK, or Ubuntu's
    /// `libvulkan-dev`), and prevents the resulting binary from starting in environments that do not
    /// support Vulkan.
    ///
    /// Note that instance/device functions are still fetched via `vkGetInstanceProcAddr` and
    /// `vkGetDeviceProcAddr` for maximum performance.
    ///
    /// Any Vulkan function acquired directly or indirectly from this [`Entry`] may be called after it
    /// is [dropped][drop()].
    #[cfg(feature = "linked")]
    #[cfg_attr(docsrs, doc(cfg(feature = "linked")))]
    pub fn linked() -> Self {
        // Sound because we're linking to Vulkan, which provides a vkGetInstanceProcAddr that has
        // defined behavior in this use.
        unsafe {
            Self::from_static_fn(crate::StaticFn {
                get_instance_proc_addr: vkGetInstanceProcAddr,
            })
        }
    }

    /// Load Vulkan library at `path`.
    ///
    /// # Safety
    ///
    /// `dlopen`ing native libraries is inherently unsafe. The safety guidelines
    /// for [`Library::new()`] and [`Library::get()`] apply here.
    ///
    /// No Vulkan functions loaded directly or indirectly from this [`Entry`]
    /// may be called after it is [dropped][drop()].
    #[cfg(feature = "loaded")]
    #[cfg_attr(docsrs, doc(cfg(feature = "loaded")))]
    pub unsafe fn load_from(path: impl AsRef<std::ffi::OsStr>) -> Result<Self, LoadingError> {
        let lib = Library::new(path.as_ref())
            .map_err(LoadingError::LibraryLoadFailure)
            .map(alloc::sync::Arc::new)?;

        let static_fn = crate::StaticFn::load_checked(|name| {
            lib.get(name.to_bytes_with_nul())
                .map(|symbol| *symbol)
                .unwrap_or(core::ptr::null_mut())
        })?;

        Ok(Self {
            _lib_guard: Some(lib),
            ..Self::from_static_fn(static_fn)
        })
    }

    /// Load entry points based on an already-loaded [`crate::StaticFn`]
    ///
    /// # Safety
    ///
    /// `static_fn` must contain valid function pointers that comply with the semantics specified
    /// by Vulkan 1.0, which must remain valid for at least the lifetime of the returned [`Entry`].
    pub unsafe fn from_static_fn(static_fn: crate::StaticFn) -> Self {
        let load_fn = move |name: &ffi::CStr| {
            mem::transmute((static_fn.get_instance_proc_addr)(
                vk::Instance::null(),
                name.as_ptr(),
            ))
        };

        Self {
            static_fn,
            entry_fn_1_0: crate::EntryFnV1_0::load(load_fn),
            entry_fn_1_1: crate::EntryFnV1_1::load(load_fn),
            #[cfg(feature = "loaded")]
            _lib_guard: None,
        }
    }

    /// Construct loader from function pointer table(s).
    ///
    /// For further versions, call [`Self::set_fp_v1_1`] and so on.
    pub fn from_table(fp_v1_0: crate::EntryFnV1_0, static_fn: crate::StaticFn) -> Self {
        Self {
            static_fn,
            entry_fn_1_0: fp_v1_0,
            entry_fn_1_1: crate::EntryFnV1_1::load(dummy_load_fn),
            #[cfg(feature = "loaded")]
            _lib_guard: None,
        }
    }

    #[inline]
    pub fn static_fn(&self) -> &crate::StaticFn {
        &self.static_fn
    }
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry").finish_non_exhaustive()
    }
}

#[cfg(feature = "linked")]
#[cfg_attr(docsrs, doc(cfg(feature = "linked")))]
impl Default for Entry {
    #[inline]
    fn default() -> Self {
        Self::linked()
    }
}

impl crate::StaticFn {
    pub fn load_checked<F>(mut _f: F) -> Result<Self, MissingEntryPoint>
    where
        F: FnMut(&ffi::CStr) -> *const ffi::c_void,
    {
        Ok(Self {
            get_instance_proc_addr: unsafe {
                let cname = c"vkGetInstanceProcAddr";
                let val = _f(cname);
                if val.is_null() {
                    return Err(MissingEntryPoint);
                } else {
                    mem::transmute::<*const ffi::c_void, vk::PFN_vkGetInstanceProcAddr>(val)
                }
            },
        })
    }
}

/// An error returned from [`StaticFn::load_checked`] on failure.
///
/// Concretely this means that the `vkGetInstanceProcAddr` symbol was not found.
#[derive(Clone, Debug)]
pub struct MissingEntryPoint;
impl fmt::Display for MissingEntryPoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Cannot load `vkGetInstanceProcAddr` symbol from library")
    }
}
impl core::error::Error for MissingEntryPoint {}

#[cfg(feature = "linked")]
extern "system" {
    fn vkGetInstanceProcAddr(
        instance: vk::Instance,
        name: *const ffi::c_char,
    ) -> vk::PFN_vkVoidFunction;
}

/// Core instance-level loader.
///
/// Provides high-level function wrappers.
///
/// Holds an [`vk::Instance`] handle. These functions may only be called with this instance object,
/// and objects derived from this instance object.
#[derive(Clone)]
pub struct Instance {
    pub(crate) handle: vk::Instance,

    pub(crate) instance_fn_1_0: crate::InstanceFnV1_0,
    pub(crate) instance_fn_1_1: crate::InstanceFnV1_1,
    pub(crate) instance_fn_1_3: crate::InstanceFnV1_3,
}

impl Instance {
    /// Load instance function pointers given a [`StaticFn`] and a Vulkan instance
    /// handle
    ///
    /// # Safety
    ///
    /// `instance` must be a live Vulkan instance created through entry points derived from
    /// `static_fn`.
    pub unsafe fn load(static_fn: &StaticFn, instance: vk::Instance) -> Self {
        Self::load_with(
            |name| mem::transmute((static_fn.get_instance_proc_addr)(instance, name.as_ptr())),
            instance,
        )
    }

    /// Load instance function pointers with a custom function pointer lookup procedure
    ///
    /// # Safety
    ///
    /// `load_fn` must return pointers to functions that conform to the `Vulkan` spec for the
    /// supplied name.
    pub unsafe fn load_with(
        mut load_fn: impl FnMut(&ffi::CStr) -> *const ffi::c_void,
        handle: vk::Instance,
    ) -> Self {
        Self {
            handle,
            instance_fn_1_0: crate::InstanceFnV1_0::load(&mut load_fn),
            instance_fn_1_1: crate::InstanceFnV1_1::load(&mut load_fn),
            instance_fn_1_3: crate::InstanceFnV1_3::load(&mut load_fn),
        }
    }

    /// Construct loader from function pointer table(s).
    ///
    /// For further versions, call [`Self::set_fp_v1_1`] and so on.
    pub fn from_table(fp_v1_0: crate::InstanceFnV1_0, handle: vk::Instance) -> Self {
        Self {
            handle,
            instance_fn_1_0: fp_v1_0,
            instance_fn_1_1: crate::InstanceFnV1_1::load(&mut dummy_load_fn),
            instance_fn_1_3: crate::InstanceFnV1_3::load(&mut dummy_load_fn),
        }
    }

    #[inline]
    pub fn handle(&self) -> vk::Instance {
        self.handle
    }
}

impl fmt::Debug for Instance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Instance")
            .field("handle", &(self.handle.as_raw() as *const u8))
            .finish_non_exhaustive()
    }
}

/// Core device-level loader.
///
/// Provides high-level function wrappers.
///
/// Holds an [`vk::Device`] handle. These functions may only be called with this device object, and objects derived from this device object.
#[derive(Clone)]
pub struct Device {
    pub(crate) handle: vk::Device,

    pub(crate) device_fn_1_0: crate::DeviceFnV1_0,
    pub(crate) device_fn_1_1: crate::DeviceFnV1_1,
    pub(crate) device_fn_1_2: crate::DeviceFnV1_2,
    pub(crate) device_fn_1_3: crate::DeviceFnV1_3,
    pub(crate) device_fn_1_4: crate::DeviceFnV1_4,
}

impl Device {
    /// Load function pointers for `device`
    ///
    /// # Safety
    ///
    /// `device` must be a live Vulkan device handle constructed from the same instance that
    /// `instance_fn` was loaded from.
    pub unsafe fn load(instance_fn: &crate::InstanceFnV1_0, device: vk::Device) -> Self {
        Self::load_with(
            |name| mem::transmute((instance_fn.get_device_proc_addr)(device, name.as_ptr())),
            device,
        )
    }

    /// Load function pointers for `device` with a custom function pointer lookup procedure
    ///
    /// # Safety
    ///
    /// `load_fn` must return pointers to functions that conform to the `Vulkan` spec for the
    /// supplied name, associated with the same instance as `device`.
    pub unsafe fn load_with(
        mut load_fn: impl FnMut(&ffi::CStr) -> *const ffi::c_void,
        handle: vk::Device,
    ) -> Self {
        Self {
            handle,
            device_fn_1_0: crate::DeviceFnV1_0::load(&mut load_fn),
            device_fn_1_1: crate::DeviceFnV1_1::load(&mut load_fn),
            device_fn_1_2: crate::DeviceFnV1_2::load(&mut load_fn),
            device_fn_1_3: crate::DeviceFnV1_3::load(&mut load_fn),
            device_fn_1_4: crate::DeviceFnV1_4::load(&mut load_fn),
        }
    }

    /// Construct loader from function pointer table(s).
    ///
    /// For further versions, call [`Self::set_fp_v1_1`] and so on.
    pub fn from_table(fp_v1_0: crate::DeviceFnV1_0, handle: vk::Device) -> Self {
        Self {
            handle,
            device_fn_1_0: fp_v1_0,
            device_fn_1_1: crate::DeviceFnV1_1::load(&mut dummy_load_fn),
            device_fn_1_2: crate::DeviceFnV1_2::load(&mut dummy_load_fn),
            device_fn_1_3: crate::DeviceFnV1_3::load(&mut dummy_load_fn),
            device_fn_1_4: crate::DeviceFnV1_4::load(&mut dummy_load_fn),
        }
    }

    #[inline]
    pub fn handle(&self) -> vk::Device {
        self.handle
    }
}

impl fmt::Debug for Device {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Device")
            .field("handle", &(self.handle.as_raw() as *const u8))
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    #[cfg(any(feature = "loaded", feature = "linked"))]
    unsafe fn works(entry: crate::Entry) {
        // even if there's no Vulkan driver available (such as in a CI), this should work
        assert!(entry.enumerate_instance_extension_properties(None).is_ok());
    }

    #[cfg(feature = "loaded")]
    #[test]
    fn loaded() {
        unsafe {
            works(crate::Entry::load().unwrap());
        }
    }

    #[cfg(feature = "linked")]
    #[test]
    fn linked() {
        unsafe {
            works(crate::Entry::linked());
        }
    }
}

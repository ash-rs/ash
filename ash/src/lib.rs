#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(not(feature = "std"), no_std)]
//! ash provides ergonomic and lightweight bindings to the Vulkan API.
//!
//! ## Getting started
//!
//! ### Loading entry-level functions
//!
//! Choose between [`Entry::load`] and [`Entry::linked`].
//!
//! ```ignore
//! let entry = ash::Entry::load()?;
//! ```
//!
//! ```ignore
//! let entry = ash::Entry::linked();
//! ```
//!
//! ### Loading instance-level functions
//!
//! Pass the highest instance version your application targets in [`vk::ApplicationInfo`].
//! In this example, we specify Vulkan 1.3.
//!
//! Specify the instance extensions you want to enable in [`vk::InstanceCreateInfo`].
//!
//! ```ignore
//! let app_info = vk::ApplicationInfo::default().api_version(vk::make_api_version(0, 1, 3, 0));
//! let instance_extensions = &[ash::ext::debug_utils::NAME.as_ptr()];
//! let instance_info = vk::InstanceCreateInfo::default()
//!     .application_info(&app_info)
//!     .enabled_extension_names(instance_extensions);
//! let instance = entry.create_instance(&instance_info, None)?;
//! ```
//!
//! ### Loading instance-level extension functions
//!
//! Make sure that these extensions were previously listed in
//! [`vk::InstanceCreateInfo::enabled_extension_names`]!
//!
//! ```ignore
//! let instance_debug_utils = ash::ext::debug_utils::Instance::load(&entry, &instance);
//! ```
//!
//! ### Loading device-level functions
//!
//! Choose a physical device from [`Instance::enumerate_physical_devices`].
//!
//! Specify the device extensions you want to enable in [`vk::DeviceCreateInfo`].
//!
//! ```ignore
//! let device_extensions = &[ash::khr::swapchain::NAME.as_ptr()];
//! let device_info =
//!     vk::DeviceCreateInfo::default().enabled_extension_names(device_extensions);
//! let device = instance.create_device(physical_device, &device_info, None)?;
//! ```
//!
//! ### Loading device-level extension functions
//!
//! Make sure that these extensions were previously listed in
//! [`vk::DeviceCreateInfo::enabled_extension_names`]!
//!
//! ```ignore
//! let device_swapchain = ash::khr::swapchain::Device::load(&instance, &device);
//! ```
//!
//! ## Crate features
//!
//! * **linked**: Link the Vulkan loader at compile time.
//! * **loaded** (default): Support searching for the Vulkan loader at runtime.
//! * **debug** (default): Whether Vulkan structs should implement `Debug`.
//! * **std** (default): Whether the standard library should be required.
//! * **provisional**: Enable provisional Vulkan extensions.
//!   May see *semver-breaking* code changes in non-breaking releases!

extern crate alloc;

#[allow(
    unused_parens,
    unused_imports,
    non_camel_case_types,
    unreachable_patterns,
    clippy::double_parens,
    clippy::missing_transmute_annotations,
    clippy::missing_safety_doc,
    clippy::too_many_arguments
)]
mod generated;
mod internal_prelude;
mod loader;

use alloc::vec::Vec;
use core::{mem, ptr};
pub use generated::*;
pub use loader::*;

/// Implemented for every object handle.
#[allow(clippy::wrong_self_convention)]
pub trait Handle: Sized {
    const TYPE: vk::ObjectType;
    fn as_raw(self) -> u64;
    fn from_raw(_: u64) -> Self;

    /// Returns whether the handle is a `NULL` value.
    ///
    /// # Example
    ///
    /// ```
    /// # use ash::vk::{Handle, Instance};
    /// let instance = Instance::null();
    /// assert!(instance.is_null());
    /// ```
    fn is_null(self) -> bool {
        self.as_raw() == 0
    }
}

impl core::error::Error for vk::Result {}

/// Result type returned from fallible wrapper functions.
pub type VkResult<T> = Result<T, vk::Result>;

/// Provided by ash
impl vk::Result {
    #[inline]
    pub fn result(self) -> VkResult<()> {
        self.result_with_success(())
    }

    #[inline]
    pub fn result_with_success<T>(self, v: T) -> VkResult<T> {
        match self {
            Self::SUCCESS => Ok(v),
            _ => Err(self),
        }
    }

    /// # Safety
    ///
    /// [`mem::MaybeUninit::assume_init`]'s safety rules apply
    /// if `self` is exactly equal to [`vk::Result::SUCCESS`], i.e. 0.
    #[inline]
    pub unsafe fn assume_init_on_success<T>(self, v: mem::MaybeUninit<T>) -> VkResult<T> {
        self.result().map(move |()| v.assume_init())
    }

    /// # Safety
    ///
    /// [`Vec::set_len`]'s safety rules apply
    /// if `self` is exactly equal to [`vk::Result::SUCCESS`], i.e. 0.
    #[inline]
    pub unsafe fn set_vec_len_on_success<T>(self, mut v: Vec<T>, len: usize) -> VkResult<Vec<T>> {
        self.result().map(move |()| {
            v.set_len(len);
            v
        })
    }
}

/// Provided by ash
impl vk::ColorComponentFlags {
    /// Contraction of [`R`][Self::R] | [`G`][Self::G] | [`B`][Self::B] | [`A`][Self::A]
    pub const RGBA: Self = Self(Self::R.0 | Self::G.0 | Self::B.0 | Self::A.0);
}

impl From<vk::Extent2D> for vk::Extent3D {
    fn from(value: vk::Extent2D) -> Self {
        Self {
            width: value.width,
            height: value.height,
            depth: 1,
        }
    }
}

impl From<vk::Extent2D> for vk::Rect2D {
    fn from(extent: vk::Extent2D) -> Self {
        Self {
            offset: Default::default(),
            extent,
        }
    }
}

#[cfg(feature = "debug")]
pub(crate) fn debug_flags<V: Into<u64> + Copy>(
    f: &mut core::fmt::Formatter<'_>,
    known: &[(V, &'static str)],
    value: V,
) -> core::fmt::Result {
    let mut first = true;
    let mut accum = value.into();
    for &(bit, name) in known {
        let bit = bit.into();
        if bit != 0 && accum & bit == bit {
            if !first {
                f.write_str(" | ")?;
            }
            f.write_str(name)?;
            first = false;
            accum &= !bit;
        }
    }
    if first || accum != 0 {
        if !first {
            f.write_str(" | ")?;
        }
        write!(f, "{accum:b}")?;
    }
    Ok(())
}

/// Repeatedly calls `f` until it does not return [`vk::Result::INCOMPLETE`] anymore, ensuring all
/// available data has been read into the vector.
///
/// See for example [`vkEnumerateInstanceExtensionProperties`]: the number of available items may
/// change between calls; [`vk::Result::INCOMPLETE`] is returned when the count increased (and the
/// vector is not large enough after querying the initial size), requiring ash to try again.
///
/// [`vkEnumerateInstanceExtensionProperties`]: https://registry.khronos.org/vulkan/specs/1.3-extensions/man/html/vkEnumerateInstanceExtensionProperties.html
pub(crate) unsafe fn read_into_uninitialized_vector<N: Copy + Default + TryInto<usize>, T>(
    mut f: impl FnMut(&mut N, *mut T) -> vk::Result,
) -> VkResult<Vec<T>>
where
    <N as TryInto<usize>>::Error: core::fmt::Debug,
{
    loop {
        let mut count = N::default();
        f(&mut count, ptr::null_mut()).result()?;
        let mut data =
            Vec::with_capacity(count.try_into().expect("`N` failed to convert to `usize`"));

        let err_code = f(&mut count, data.as_mut_ptr());
        if err_code != vk::Result::INCOMPLETE {
            break err_code.set_vec_len_on_success(
                data,
                count.try_into().expect("`N` failed to convert to `usize`"),
            );
        }
    }
}

/// An error returned from setters that write strings into static arrays.
#[derive(Debug)]
pub struct CStrTooLargeForStaticArray {
    pub static_array_size: usize,
    pub c_str_size: usize,
}

impl core::error::Error for CStrTooLargeForStaticArray {}
impl core::fmt::Display for CStrTooLargeForStaticArray {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "static `c_char` target array of length `{}` is too small to write a `CStr` (with `NUL`-terminator) of length `{}`",
            self.static_array_size, self.c_str_size
        )
    }
}

pub(crate) const fn write_c_str_slice_with_nul(
    target: &mut [core::ffi::c_char],
    str: &core::ffi::CStr,
) -> Result<(), CStrTooLargeForStaticArray> {
    let bytes = str.to_bytes_with_nul();
    // SAFETY: cast from c_char to u8 is ok because c_char is always one byte
    let bytes = unsafe { core::slice::from_raw_parts(bytes.as_ptr().cast(), bytes.len()) };
    let static_array_size = target.len();
    if static_array_size < bytes.len() {
        return Err(CStrTooLargeForStaticArray {
            static_array_size,
            c_str_size: bytes.len(),
        });
    }
    target.split_at_mut(bytes.len()).0.copy_from_slice(bytes);
    Ok(())
}

pub(crate) const fn wrap_c_str_slice_until_nul(
    str: &[core::ffi::c_char],
) -> Result<&core::ffi::CStr, core::ffi::FromBytesUntilNulError> {
    // SAFETY: The cast from c_char to u8 is ok because a c_char is always one byte.
    let bytes = unsafe { core::slice::from_raw_parts(str.as_ptr().cast(), str.len()) };
    core::ffi::CStr::from_bytes_until_nul(bytes)
}

/// Iterates through the pointer chain. Includes the item that is passed into the function. Stops at
/// the last [`vk::BaseOutStructure`] that has a null [`vk::BaseOutStructure::p_next`] field.
pub(crate) unsafe fn ptr_chain_iter<'a, T: TaggedStructure<'a>>(
    ptr: &mut T,
) -> impl Iterator<Item = *mut vk::BaseOutStructure<'_>> {
    let ptr = <*mut T>::cast::<vk::BaseOutStructure<'_>>(ptr);
    (0..).scan(ptr, |p_ptr, _| {
        if p_ptr.is_null() {
            return None;
        }
        let n_ptr = (**p_ptr).p_next;
        let old = *p_ptr;
        *p_ptr = n_ptr;
        Some(old)
    })
}

/// Implemented for every structure that can be extended by other structures.
///
/// # Safety
///
/// Structures implementing this trait are layout-compatible with [`vk::BaseInStructure`] and
/// [`vk::BaseOutStructure`]. Such structures have an `s_type` field indicating its type, which must
/// always match the value of [`TaggedStructure::STRUCTURE_TYPE`].
pub unsafe trait TaggedStructure<'a>: Sized {
    const STRUCTURE_TYPE: vk::StructureType;

    /// Prepends the given extension struct between the root and the first pointer. This method is
    /// only available on structs that can be passed to a function directly. Only valid extension
    /// structs can be pushed into the chain.
    /// If the chain looks like `A -> B -> C`, and you call `A.push(&mut D)`, then the
    /// chain will look like `A -> D -> B -> C`.
    ///
    /// # Panics
    /// If `next` contains a pointer chain of its own, this function will panic.  Call `unsafe`
    /// [`Self::extend()`] to insert this chain instead.
    fn push<'b: 'a, T: Extends<Self> + TaggedStructure<'b>>(mut self, next: &'a mut T) -> Self {
        // SAFETY: All implementers of `TaggedStructure` are required to have the `BaseOutStructure` layout
        let slf_base = unsafe { &mut *<*mut _>::cast::<vk::BaseOutStructure<'_>>(&mut self) };
        // SAFETY: All implementers of `T: TaggedStructure` are required to have the `BaseOutStructure` layout
        let next_base = unsafe { &mut *<*mut T>::cast::<vk::BaseOutStructure<'_>>(next) };
        // `next` here can contain a pointer chain.  This function refuses to insert the struct,
        // in favour of calling unsafe extend().
        assert!(
            next_base.p_next.is_null(),
            "push() expects a struct without an existing p_next pointer chain (equal to NULL)"
        );
        next_base.p_next = slf_base.p_next;
        slf_base.p_next = next_base;
        self
    }

    /// Prepends the given extension struct between the root and the first pointer. This method is
    /// only available on structs that can be passed to a function directly. Only valid extension
    /// structs can be pushed into the chain.
    /// If the chain looks like `A -> B -> C` and `D -> E`, and you call `A.extend(&mut D)`,
    /// then the chain will look like `A -> D -> E -> B -> C`.
    ///
    /// # Safety
    /// This function will walk the [`vk::BaseOutStructure::p_next`] chain of `next`, requiring
    /// all non-`NULL` pointers to point to a valid Vulkan structure starting with the
    /// [`vk::BaseOutStructure`] layout.
    ///
    /// The last struct in this chain (i.e. the one where `p_next` is `NULL`) must be writable
    /// memory, as its `p_next` field will be updated with the value of `self.p_next`.
    unsafe fn extend<'b: 'a, T: Extends<Self> + TaggedStructure<'b>>(
        mut self,
        next: &'a mut T,
    ) -> Self {
        // `next` here can contain a pointer chain. This means that we must correctly attach he head
        // to the root and the tail to the rest of the chain For example:
        //
        // next = A -> B
        // Before: `Root -> C -> D -> E`
        // After: `Root -> A -> B -> C -> D -> E`
        //                 ^^^^^^
        //                 next chain
        let slf_base = unsafe { &mut *<*mut _>::cast::<vk::BaseOutStructure<'_>>(&mut self) };
        let next_base = <*mut T>::cast::<vk::BaseOutStructure<'_>>(next);
        let last_next = ptr_chain_iter(next).last().unwrap();
        (*last_next).p_next = slf_base.p_next;
        slf_base.p_next = next_base;
        self
    }
}

/// Implemented for every structure that extends base structure `B`.
///
/// Concretely that means struct `B` is listed in its array of
/// [`structextends` in the Vulkan registry][1].
///
/// # Safety
///
/// Similar to [`TaggedStructure`], all `unsafe` implementers of this trait must guarantee that
/// their structure is layout-compatible [`vk::BaseInStructure`] and [`vk::BaseOutStructure`].
///
/// [1]: https://registry.khronos.org/vulkan/specs/latest/styleguide.html#extensions-interactions
pub unsafe trait Extends<B> {}

/// Implemented for the type of the values of each [`vk::LayerSettingTypeEXT`], so that
/// [`vk::LayerSettingEXT::values()`] can take a slice of them:
///
/// - `BOOL32`: [`vk::Bool32`]
/// - `INT32` and `INT64`: [`i32`] and [`i64`]
/// - `UINT32` and `UINT64`: [`u32`] and [`u64`]
/// - `FLOAT32` and `FLOAT64`: [`f32`] and [`f64`]
/// - `STRING`: `*const c_char`, each pointing to a `NUL`-terminated string
///
/// [`vk::Bool32`] is an alias of [`u32`], so `BOOL32` and `UINT32` settings take the same type and
/// [`vk::LayerSettingEXT::values()`] cannot set `ty`: set it with [`vk::LayerSettingEXT::ty()`].
pub trait LayerSettingValue {}
impl LayerSettingValue for u32 {}
impl LayerSettingValue for i32 {}
impl LayerSettingValue for i64 {}
impl LayerSettingValue for u64 {}
impl LayerSettingValue for f32 {}
impl LayerSettingValue for f64 {}
impl LayerSettingValue for *const core::ffi::c_char {}

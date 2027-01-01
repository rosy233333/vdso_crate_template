//! 原地初始化trait，用于空间过大或被pin（例如包含自引用）的数据的初始化。
//! 若不属于上述情况，可以继续使用原有的Default trait。
//!
//! 本文件引用并修改了[default-boxed](https://github.com/upsuper/default-boxed)中的代码。

use core::ptr;

pub use default_in_place_derive::DefaultInPlace;

/// 原地初始化trait，用于空间过大或被pin（例如包含自引用）的数据的初始化。
/// 实现Default会自动实现此trait，但这种情况下使用Default的栈上初始化再拷贝，不是原地初始化。
pub unsafe trait DefaultInPlace {
    /// Fill the given memory location with default value.
    ///
    /// # Safety
    ///
    /// For callers, behavior is undefined if `ptr` is not valid for writes, or it is not properly
    /// aligned.
    ///
    /// For impls, behavior is undefined if this method reads from `ptr`.
    unsafe fn default_in_place(ptr: *mut Self);
}

unsafe impl<T: Default> DefaultInPlace for T {
    unsafe fn default_in_place(ptr: *mut Self) {
        ptr::write(ptr, Default::default());
    }
}

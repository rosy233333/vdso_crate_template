//! 声明共享数据结构。
//!
//! 在vDSO库中，需要区分共享数据和私有数据。
//!
//! 共享数据存放在vVAR数据区中，由[`vvar_data!`](`crate::vvar_data!`)定义。
//! vDSO库通过[`get_vvar_data!`](`crate::get_vvar_data!`)访问共享数据。
//! 所有进程和内核访问同一份共享数据，在一个地址空间中对共享数据的修改会被其它地址空间看到。
//!
//! 私有数据则存放在vDSO库自身的数据段中，通过一般的静态变量声明方式定义，
//! 仅供vDSO库内部使用。
//! 不同地址空间使用vDSO库时，私有数据写时复制，互不影响。
//!
//! ## 包含
//!
//! - [`vvar_data!`](`crate::vvar_data!`)
//! - [`get_vvar_data!`](`crate::get_vvar_data!`)

mod default_in_place;
pub use default_in_place::DefaultInPlace;

/// 声明共享数据结构。
///
/// 使用方式：
///
/// - 类似于struct的定义，在大括号中声明每一项的名称和类型。
///     - 每一项的类型都需要实现`DefaultInPlace`和`Sync` trait。
///         - 其中，`DefaultInPlace`是`一个用于支持原地初始化的trait。对于空间较小且无自引用的字段而言，
///           可以直接实现`Default` trait进行需要栈拷贝的初始化，`DefaultInPlace` trait会自动实现。
///           对于空间较大（栈拷贝可能爆栈）或有自引用的字段而言，则需要专门实现`DefaultInPlace` trait以进行原地初始化。
/// - 需要在crate的根模块下使用该宏。
/// - 在项目各处通过[`get_vvar_data!`](`crate::get_vvar_data!`)获取共享数据结构的引用。
#[macro_export]
macro_rules! vvar_data {
    ($($(#[doc = $doc:literal])* $i:ident: $t:ty),* $(,)?) => {
        #[allow(missing_docs)]
        #[derive($crate::DefaultInPlace)]
        #[repr(C)]
        pub struct VvarData {
            $(
                $(#[doc = $doc])*
                pub $i: $t
            ),*
        }

        trait VvarDataRequirements: $crate::DefaultInPlace + Sync {}
        impl VvarDataRequirements for VvarData {}

        pub use $crate::DefaultInPlace;
    };
}

/// 生成获取共享数据结构的引用的代码。
///
/// 参数：
///
/// - $1: 共享数据结构的字段名（在[`vvar_data!`](`crate::vvar_data!`)中定义）。
/// - $2: 映射代码和数据段过程中的页面大小（`usize`类型）（可不填写，则默认为4K）。
///
/// 返回值：`&'static T`类型，代表对相应结构的引用
///
#[macro_export]
macro_rules! get_vvar_data {
    ($i:ident, $e:expr) => {{
        let vvar_size = (core::mem::size_of::<crate::VvarData>() + ($e - 1)) & !($e - 1);
        let data_base = $crate::vvar_data::get_code_base($e) - vvar_size;
        let vvar_data_ref = unsafe { &*(data_base as *const crate::VvarData) };
        &(vvar_data_ref.$i)
    }};
    ($i:ident) => {{
        let vvar_size = (core::mem::size_of::<crate::VvarData>() + (0x1000 - 1)) & !(0x1000 - 1);
        let data_base = $crate::vvar_data::get_code_base(0x1000) - vvar_size;
        let vvar_data_ref = unsafe { &*(data_base as *const crate::VvarData) };
        &(vvar_data_ref.$i)
    }};
}

/// 此处的pub仅用于在动态符号表中得到该函数的地址以便检查
///
/// 该函数不应被用户直接调用
///
/// [`get_code_base`] 会从当前代码所在页开始，向前扫描 ELF 头，
/// 从而定位 vDSO 的真实映射基址。
#[inline(never)]
#[no_mangle]
// #[link_section = ".text.start"]
pub fn get_code_base(page_size: usize) -> usize {
    let pc = unsafe { hal::asm::get_pc() };
    // pc & !(page_size - 1)
    let mut elf_base = pc & !(page_size - 1);
    loop {
        let magic = unsafe { core::ptr::read_unaligned(elf_base as *const [u8; 4]) };
        if magic == [0x7f, b'E', b'L', b'F'] {
            return elf_base;
        }
        elf_base -= page_size;
    }
}

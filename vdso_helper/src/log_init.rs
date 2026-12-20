//! vDSO 侧日志初始化与转发。
//!
//! vDSO 和宿主内核是独立链接的二进制，不能把 `dyn log::Log`、
//! `log::Record` 或 `fmt::Arguments` 当作稳定 ABI 跨边界传递。本模块在
//! vDSO 内保留标准 `log` facade，并把已经格式化的 UTF-8 字节通过 C ABI
//! 回调交给宿主。使用者仍然只需在 vDSO 源码中调用 `log::info!` 等宏。

use core::{
    fmt::{self, Write},
    sync::atomic::{AtomicUsize, Ordering},
};

use log::{Level, LevelFilter, Log, Metadata, Record};

const LOG_BUFFER_SIZE: usize = 1024;

/// 宿主回调参数依次为：level、target 指针/长度、message 指针/长度。
type LogCallback = unsafe extern "C" fn(usize, *const u8, usize, *const u8, usize);

static CALLBACK: AtomicUsize = AtomicUsize::new(0);
static MAX_LEVEL: AtomicUsize = AtomicUsize::new(0);
static LOGGER: VdsoLogger = VdsoLogger;

/// 初始化 vDSO 内部的 `log` facade。
///
/// 用户不需要手动调用；`build_vdso` 在 `BuildConfig::log` 为 `true` 时，
/// 会在生成的宿主 API 中自动安装回调。
///
/// 这里只跨 vDSO 边界传递 C ABI 标量和字节切片，不传递任何 Rust trait
/// object 或 `log` crate 私有类型，因此宿主与 vDSO 可以独立链接，甚至使用
/// 不同的 `log` crate 补丁版本。
#[no_mangle]
pub extern "C" fn init_log(callback: usize, max_level: usize) {
    assert_ne!(callback, 0, "vDSO log callback must not be null");
    CALLBACK.store(callback, Ordering::Release);

    let max_level = max_level.min(5);
    MAX_LEVEL.store(max_level, Ordering::Release);
    log::set_logger(&LOGGER).expect("vDSO logger already initialized");
    log::set_max_level(level_filter(max_level));
}

struct VdsoLogger;

impl Log for VdsoLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        level_number(metadata.level()) <= MAX_LEVEL.load(Ordering::Acquire)
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }

        let callback = CALLBACK.load(Ordering::Acquire);
        if callback == 0 {
            return;
        }

        // 调度器日志路径不能依赖堆分配。固定栈缓冲也避免在 allocator 尚未
        // 完成初始化时递归进入分配器。
        let mut message = LogBuffer::new();
        let _ = write!(&mut message, "{}", record.args());
        message.finish();

        let target = record.target().as_bytes();
        let callback: LogCallback = unsafe { core::mem::transmute(callback) };
        unsafe {
            callback(
                level_number(record.level()),
                target.as_ptr(),
                target.len(),
                message.bytes.as_ptr(),
                message.len,
            )
        };
    }

    fn flush(&self) {}
}

struct LogBuffer {
    bytes: [u8; LOG_BUFFER_SIZE],
    len: usize,
    truncated: bool,
}

impl LogBuffer {
    const fn new() -> Self {
        Self {
            bytes: [0; LOG_BUFFER_SIZE],
            len: 0,
            truncated: false,
        }
    }

    fn finish(&mut self) {
        const SUFFIX: &[u8] = b"...<truncated>";
        if !self.truncated {
            return;
        }

        let suffix_len = SUFFIX.len().min(LOG_BUFFER_SIZE);
        let mut start = LOG_BUFFER_SIZE - suffix_len;
        // 给截断标记腾位置时不能覆盖 UTF-8 字符的一部分，否则宿主收到的
        // message 就不再是合法 UTF-8。
        while start > 0 && core::str::from_utf8(&self.bytes[..start]).is_err() {
            start -= 1;
        }
        self.bytes[start..start + suffix_len].copy_from_slice(&SUFFIX[SUFFIX.len() - suffix_len..]);
        self.len = start + suffix_len;
    }
}

impl fmt::Write for LogBuffer {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        if self.truncated {
            return Ok(());
        }

        let available = LOG_BUFFER_SIZE - self.len;
        let mut copy_len = available.min(value.len());
        while !value.is_char_boundary(copy_len) {
            copy_len -= 1;
        }
        self.bytes[self.len..self.len + copy_len].copy_from_slice(&value.as_bytes()[..copy_len]);
        self.len += copy_len;
        self.truncated |= copy_len != value.len();
        Ok(())
    }
}

const fn level_number(level: Level) -> usize {
    match level {
        Level::Error => 1,
        Level::Warn => 2,
        Level::Info => 3,
        Level::Debug => 4,
        Level::Trace => 5,
    }
}

const fn level_filter(level: usize) -> LevelFilter {
    match level {
        0 => LevelFilter::Off,
        1 => LevelFilter::Error,
        2 => LevelFilter::Warn,
        3 => LevelFilter::Info,
        4 => LevelFilter::Debug,
        _ => LevelFilter::Trace,
    }
}

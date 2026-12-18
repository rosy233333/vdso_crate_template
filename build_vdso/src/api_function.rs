use regex::Regex;

// VD-01 审核：导出名单与 wrapper 共用声明信息，避免合法的 unsafe C 接口只在一侧出现。
pub(crate) struct ApiFunction {
    pub(crate) name: String,
    pub(crate) args: String,
    pub(crate) is_unsafe: bool,
}

impl ApiFunction {
    // VD-02 审核：安全性与 C ABI 都属于被调用函数的类型，不能统一转成普通 Rust fn。
    pub(crate) fn pointer_type(&self) -> String {
        let safety = if self.is_unsafe { "unsafe " } else { "" };
        format!("{safety}extern \"C\" fn{}", self.args)
    }

    pub(crate) fn wrapper(&self, fn_args: &str) -> String {
        let safety = if self.is_unsafe { "unsafe " } else { "" };
        let safety_doc = if self.is_unsafe {
            "/// # Safety\n/// 调用者必须满足原 vDSO 同名接口的全部安全前提；本 wrapper 不校验裸指针或对象生命周期。\n"
        } else {
            ""
        };
        let call = if self.is_unsafe {
            format!("unsafe {{ f({fn_args}) }}")
        } else {
            format!("f({fn_args})")
        };
        format!(
            r#"
{safety_doc}pub {safety}fn {name}{args} {{
    if let Some(f) = unsafe {{ VDSO_VTABLE.{name} }} {{
        #[cfg(feature = "log")]
        log::debug!("Calling {name} at 0x{{:x}}.", f as *const () as usize);
        let res = {call};
        #[cfg(feature = "log")]
        log::debug!("Returned from {name}.");
        res
    }} else {{
        panic!("{name} is not initialized")
    }}
}}
"#,
            name = self.name,
            args = self.args,
        )
    }
}

pub(crate) fn api_functions(source: &str) -> Vec<ApiFunction> {
    // VD-01 审核：保留换行作为空白；继续排除整行注释，兼容现有源码扫描范围。
    // 这里只扩展已有声明语法，不声称支持宏展开或完整的 cfg/Rust 语法解析。
    let source = source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let re = Regex::new(
        r#"(?s)#\[(?:unsafe\(no_mangle\)|no_mangle)\]\s*pub\s+(unsafe\s+)?extern\s+"C"\s+fn\s+([A-Za-z0-9_]+)\s*(\([^{}]*\)[^{}]*)\{"#,
    )
    .unwrap();
    re.captures_iter(&source)
        .map(|capture| ApiFunction {
            name: capture[2].to_owned(),
            // 现有参数名提取器按单行处理；合并空白而非删除，避免 unsafe/external 类型粘连。
            args: capture[3].split_whitespace().collect::<Vec<_>>().join(" "),
            is_unsafe: capture.get(1).is_some(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_safe_and_unsafe_c_apis_with_multiline_signatures() {
        let functions = api_functions(
            r#"
// #[unsafe(no_mangle)] pub extern "C" fn commented() {}
#[unsafe(no_mangle)]
pub extern "C" fn ordinary(id: u32) -> bool { true }
#[unsafe(no_mangle)]
pub unsafe
extern "C" fn shared_notify(
    id: u32,
    out: *mut crate::PendingSharedWake,
) -> isize { 0 }
#[no_mangle]
pub unsafe extern "C" fn retry_shared_wake(pending: *mut PendingSharedWake) -> isize { 0 }
"#,
        );
        assert_eq!(functions.len(), 3);
        assert_eq!(functions[0].name, "ordinary");
        assert!(!functions[0].is_unsafe);
        assert_eq!(functions[1].name, "shared_notify");
        assert!(functions[1].is_unsafe);
        assert!(functions[1].args.contains("*mut crate::PendingSharedWake"));
        assert_eq!(functions[2].name, "retry_shared_wake");
        assert!(functions[2].is_unsafe);
    }

    #[test]
    fn preserves_unsafe_in_pointer_and_wrapper() {
        let function = api_functions(
            r#"#[unsafe(no_mangle)] pub unsafe extern "C" fn retry_shared_wake(pending: *mut PendingSharedWake) -> isize { 0 }"#,
        )
        .remove(0);
        assert_eq!(
            function.pointer_type(),
            "unsafe extern \"C\" fn(pending: *mut PendingSharedWake) -> isize"
        );
        let wrapper = function.wrapper("pending");
        assert!(wrapper.contains("pub unsafe fn retry_shared_wake("));
        assert!(wrapper.contains("let res = unsafe { f(pending) };"));
        assert!(wrapper.contains("# Safety"));
    }

    #[test]
    fn keeps_safe_wrapper_safe_and_pointer_c_abi() {
        let function = api_functions(
            r#"#[unsafe(no_mangle)] pub extern "C" fn ordinary(id: u32) -> bool { true }"#,
        )
        .remove(0);
        assert_eq!(function.pointer_type(), "extern \"C\" fn(id: u32) -> bool");
        let wrapper = function.wrapper("id");
        assert!(wrapper.contains("pub fn ordinary("));
        assert!(wrapper.contains("let res = f(id);"));
    }
}

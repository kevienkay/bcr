/// 文本格式转换。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConvertMode {
    /// Trim 行尾空白（逐行保留各自行尾风格 CRLF/LF）
    Trim,
    /// Tabs → 空格（4 空格）
    TabsToSpaces,
    /// 行尾 → CRLF
    ToCrlf,
    /// 行尾 → LF
    ToLf,
}

/// P42-1：按模式转换文本内容（纯函数，供 TextEditTab/DiffTab 共用）
pub fn convert_content(content: &str, mode: ConvertMode) -> String {
    match mode {
        ConvertMode::Trim => {
            let mut new = String::new();
            for line in content.split_inclusive('\n') {
                let (body, ending) = if let Some(stripped) = line.strip_suffix("\r\n") {
                    (stripped, "\r\n")
                } else if let Some(stripped) = line.strip_suffix('\n') {
                    (stripped, "\n")
                } else {
                    (line, "")
                };
                new.push_str(body.trim_end());
                new.push_str(ending);
            }
            new
        }
        ConvertMode::TabsToSpaces => content.replace('\t', "    "),
        ConvertMode::ToCrlf => content.replace("\r\n", "\n").replace('\n', "\r\n"),
        ConvertMode::ToLf => content.replace("\r\n", "\n"),
    }
}

// Windows 正式分发：把 assets/duetdiff/duetdiff.ico 嵌入 bcr.exe（资源节），
// 资源管理器中显示图标、MSI 快捷方式可复用同一份 icon。
// 其他平台无操作。
#[cfg(windows)]
fn main() {
    let mut res = winresource::WindowsResource::new();
    res.set("ProductName", "DuetDiff");
    res.set("FileDescription", "DuetDiff");
    res.set_icon("assets/duetdiff/duetdiff.ico");
    res.set_manifest(r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
        <application xmlns="urn:schemas-microsoft-com:asm.v3">
            <windowsSettings>
                <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
                <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
            </windowsSettings>
        </application>
    </assembly>"#);
    res.set_language(0x0409); // en-US，避免中文 locale 导致资源解析问题
    if let Err(e) = res.compile() {
        eprintln!("winresource compile failed: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {}

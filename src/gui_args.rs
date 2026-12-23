/// GUI 子命令参数
#[derive(clap::Args, Debug, Default)]
pub struct GuiArgs {
    /// 左侧文件/目录（与 RIGHT 组成并排 diff 或目录对比）
    pub left: Option<String>,

    /// 右侧文件/目录
    pub right: Option<String>,

    /// 从文件管理器打开所选文件或文件夹，按顺序每两个建一个比较标签。
    #[arg(long, num_args = 0.., conflicts_with_all = ["left", "right", "workspace", "edit", "merge", "merge_dir", "patch"])]
    pub open: Vec<String>,

    /// 从文件管理器保存左侧路径。
    #[arg(long, hide = true, conflicts_with_all = ["compare_with_left", "open", "left", "right", "workspace", "edit", "merge", "merge_dir", "patch"])]
    pub select_left: Option<String>,

    /// 从文件管理器比较当前路径和之前选中的左侧。
    #[arg(long, hide = true, conflicts_with_all = ["open", "left", "right", "workspace", "edit", "merge", "merge_dir", "patch"])]
    pub compare_with_left: Option<String>,

    /// 文本合并：LEFT RIGHT，或 BASE LEFT RIGHT
    #[cfg_attr(not(feature = "legacy-egui"), arg(long = "merge", num_args = 2..=3, value_name = "FILE"))]
    #[cfg_attr(feature = "legacy-egui", arg(long = "merge", num_args = 3, value_names = ["BASE", "LEFT", "RIGHT"]))]
    pub merge: Option<Vec<String>>,

    /// 忽略所有空白差异
    #[arg(long)]
    pub ignore_whitespace: bool,

    /// 忽略行尾空白差异
    #[arg(long)]
    pub ignore_trailing: bool,

    /// 忽略大小写差异
    #[arg(long)]
    pub ignore_case: bool,

    /// 忽略行尾 CR/LF 差异（CRLF vs LF）
    #[arg(long)]
    pub ignore_crlf: bool,

    /// 忽略匹配正则的行（内容过滤：如版本号/时间戳行，可重复）
    #[arg(long = "ignore-lines")]
    pub ignore_lines: Vec<String>,

    /// P37-1g：文本编辑（单文件，BC `-edit` 等价）
    #[arg(long = "edit")]
    pub edit: Option<String>,

    /// P37-1h：补丁视图（单 .patch/.diff 文件，BC Text Patch）
    #[arg(long = "patch")]
    pub patch: Option<String>,

    /// 文件夹合并：LEFT RIGHT OUT，或 BASE LEFT RIGHT OUT
    #[cfg_attr(not(feature = "legacy-egui"), arg(long = "merge-dir", num_args = 3..=4, value_name = "DIR"))]
    #[cfg_attr(
        feature = "legacy-egui",
        arg(long = "merge-dir", num_args = 4, value_name = "DIR")
    )]
    pub merge_dir: Option<Vec<String>>,

    /// 启动时载入工作空间文件（TOML）。
    #[arg(long = "workspace")]
    pub workspace: Option<String>,
}

impl GuiArgs {
    pub fn resolve_shell_selection(&mut self) -> anyhow::Result<bool> {
        if self.select_left.is_none() && self.compare_with_left.is_none() {
            return Ok(false);
        }
        use std::io::Write as _;
        let state = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .or_else(|| std::env::var_os("HOME"))
            .map(std::path::PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("无法找到当前用户的配置目录"))?;
        let path = state.join(".bcr-selected-left");
        if let Some(left) = self.select_left.take() {
            let left = std::path::absolute(left)?;
            anyhow::ensure!(left.exists(), "左侧路径不存在");
            let mut file = tempfile::NamedTempFile::new_in(&state)?;
            file.write_all(left.to_string_lossy().as_bytes())?;
            file.persist(path)?;
            return Ok(true);
        }
        let left = std::fs::read_to_string(path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                anyhow::anyhow!("请先在文件管理器中选择左侧")
            } else {
                error.into()
            }
        })?;
        anyhow::ensure!(
            std::path::Path::new(&left).exists(),
            "已选择的左侧路径不存在"
        );
        self.open = vec![left, self.compare_with_left.take().unwrap()];
        Ok(false)
    }
}

/// GUI 子命令参数
#[derive(clap::Args, Debug, Default)]
pub struct GuiArgs {
    /// 左侧文件/目录（与 RIGHT 组成并排 diff 或目录对比）
    pub left: Option<String>,

    /// 右侧文件/目录
    pub right: Option<String>,

    /// 三路合并：BASE LEFT RIGHT（三个位置参数）
    #[arg(long = "merge", num_args = 3, value_names = ["BASE", "LEFT", "RIGHT"])]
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

    /// P37-1i：文件夹合并（BASE LEFT RIGHT 输出目录，BC Folder Merge）
    #[arg(long = "merge-dir", num_args = 4, value_names = ["BASE", "LEFT", "RIGHT", "OUT"])]
    pub merge_dir: Option<Vec<String>>,

    /// P65：启动时载入工作空间文件（TOML，含多个会话标签）——
    /// 「移动标签页到新窗口」用它在新区进程里重建被移动的标签。
    #[arg(long = "workspace")]
    pub workspace: Option<String>,
}

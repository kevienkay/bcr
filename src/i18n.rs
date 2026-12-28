//! 国际化（i18n）：10 种语言支持。
//!
//! 支持语言：中文(zh)、英语(en)、德语(de)、日语(ja)、韩语(ko)、
//! 西班牙语(es)、葡萄牙语(pt)、阿拉伯语(ar)、俄语(ru)、法语(fr)。
//!
//! 用法：
//! - CLI：`bcr --lang de ...` 或环境变量 `BCR_LANG=de`
//! - GUI：工具栏语言下拉（持久化到 `~/.bcr-gui.toml`）
//! - 代码内：`crate::i18n::t(Key::NotDir)` 返回当前语言的静态字符串

use std::sync::atomic::{AtomicU8, Ordering};

/// 支持的语言
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
    De,
    Ja,
    Ko,
    Es,
    Pt,
    Ar,
    Ru,
    Fr,
}

impl Lang {
    /// 全部语言（GUI 下拉顺序）
    pub const ALL: [Lang; 10] = [
        Lang::Zh,
        Lang::En,
        Lang::De,
        Lang::Ja,
        Lang::Ko,
        Lang::Es,
        Lang::Pt,
        Lang::Ar,
        Lang::Ru,
        Lang::Fr,
    ];

    /// 解析语言代码：支持 "zh"、"zh-CN"、"en" 等；前缀匹配
    pub fn parse(s: &str) -> Option<Lang> {
        let code = s
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        match code.as_str() {
            "zh" | "cn" => Some(Lang::Zh),
            "en" => Some(Lang::En),
            "de" => Some(Lang::De),
            "ja" | "jp" => Some(Lang::Ja),
            "ko" | "kr" => Some(Lang::Ko),
            "es" => Some(Lang::Es),
            "pt" => Some(Lang::Pt),
            "ar" => Some(Lang::Ar),
            "ru" => Some(Lang::Ru),
            "fr" => Some(Lang::Fr),
            _ => None,
        }
    }

    /// ISO 639-1 代码
    pub fn code(self) -> &'static str {
        match self {
            Lang::Zh => "zh",
            Lang::En => "en",
            Lang::De => "de",
            Lang::Ja => "ja",
            Lang::Ko => "ko",
            Lang::Es => "es",
            Lang::Pt => "pt",
            Lang::Ar => "ar",
            Lang::Ru => "ru",
            Lang::Fr => "fr",
        }
    }

    /// 语言本地名称（GUI 下拉显示）
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Zh => "中文",
            Lang::En => "English",
            Lang::De => "Deutsch",
            Lang::Ja => "日本語",
            Lang::Ko => "한국어",
            Lang::Es => "Español",
            Lang::Pt => "Português",
            Lang::Ar => "العربية",
            Lang::Ru => "Русский",
            Lang::Fr => "Français",
        }
    }

    /// 尝试从环境变量 BCR_LANG 推断。
    ///
    /// 只认应用自己的 BCR_LANG，不读系统 LANG/LC_ALL：
    /// 默认语言固定为中文（验收标准），避免 CI/服务器 locale 为
    /// en_US 等时程序被意外切成英文。用户想换语言请显式用
    /// `--lang` 或 `BCR_LANG`。
    pub fn from_env() -> Option<Lang> {
        if let Ok(v) = std::env::var("BCR_LANG") {
            return Lang::parse(&v);
        }
        None
    }

    /// 从系统区域设置（LANG/LC_ALL/LANGUAGE）推断语言，用于"跟随当前系统语言"的默认值。
    /// 例如 `zh_CN.UTF-8` → Zh、`ja_JP` → Ja、`en_US.UTF-8` → En、`de_DE` → De。
    pub fn from_system() -> Option<Lang> {
        for var in ["LC_ALL", "LANG", "LANGUAGE"] {
            if let Ok(v) = std::env::var(var) {
                if let Some(l) = Lang::from_locale(&v) {
                    return Some(l);
                }
            }
        }
        None
    }

    /// 从单个区域串（如 `ja_JP.UTF-8` / `zh_CN` / 直接 `ja`）解析语言。
    fn from_locale(s: &str) -> Option<Lang> {
        let s = s.split(['.', '@']).next().unwrap_or(s);
        let lower = s.to_lowercase();
        let prefix = lower.split('_').next().unwrap_or(&lower);
        match prefix {
            "zh" | "cn" => Some(Lang::Zh),
            "en" => Some(Lang::En),
            "de" => Some(Lang::De),
            "ja" | "jp" => Some(Lang::Ja),
            "ko" | "kr" => Some(Lang::Ko),
            "es" => Some(Lang::Es),
            "pt" => Some(Lang::Pt),
            "ar" => Some(Lang::Ar),
            "ru" => Some(Lang::Ru),
            "fr" => Some(Lang::Fr),
            _ => None,
        }
    }
}

/// 翻译键（覆盖 CLI 输出与 GUI 文案）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // P58: 少量键在迁移后未再使用(键名保留待后续)
pub enum Key {
    // ---- CLI 通用 ----
    /// 无法读取 {}: {}
    CannotRead,
    /// 不是目录: {}
    NotDir,
    /// 过滤规则错误: {}
    FilterError,
    /// 打开 {} 失败: {}
    OpenFailed,
    /// 扫描失败: {}
    ScanFailed,
    /// 写入 {} 失败: {}
    WriteFailed,
    /// 复制 {} 失败: {}
    CopyFailed,
    /// 删除 {} 失败: {}
    DeleteFailed,
    /// 读取 {} 失败: {}（保留：部分路径仍可能使用）
    #[allow(dead_code)]
    ReadFailed,
    /// 二进制文件: {}（不支持文本处理）
    BinaryFile,
    /// 文件过大: {}（超过 {}MB 上限）
    FileTooLarge,
    /// 统计: {} 相同, {} 仅左侧, {} 仅右侧, {} 内容不同
    SummaryCompare,
    /// 移动/重命名: {} 对
    SummaryMoved,
    /// 报告生成时间（HTML 页脚）
    ReportGeneratedAt,
    /// 会话已存在: {}
    SessionExists,
    /// 会话已保存: {}
    SessionSaved,
    /// 会话写入失败: {}
    SessionWriteFailed,
    /// 暂无会话（用 duetdiff session save <name> <left> <right> 保存）
    SessionEmpty,
    /// 会话不存在: {}
    SessionNotFound,
    /// 会话已删除: {}
    SessionDeleted,
    /// Profile 已存在: {}（P10）
    ProfileExists,
    /// Profile 已保存: {}（P10）
    ProfileSaved,
    /// Profile 写入失败: {}（P10）
    ProfileWriteFailed,
    /// 暂无 Profile（用 duetdiff profile save <name> 保存）（P10）
    ProfileEmpty,
    /// Profile 不存在: {}（P10）
    ProfileNotFound,
    /// Profile 已删除: {}（P10）
    ProfileDeleted,
    /// [MOVE] {} -> {}（同步重命名标签）
    TagRename,
    /// 重命名 {} -> {} 失败: {}
    RenameFailed,
    /// [RMDIR] {}（删除空目录标签）
    TagRmDir,
    /// 删除目录 {} 失败: {}
    RmDirFailed,
    /// 清理空目录: {} 个
    SummaryRmDir,
    /// 三路统计: {} 相同, {} 仅BASE, {} 仅LEFT, {} 仅RIGHT, {} 删除, {} 修改, {} 冲突
    SummaryCompare3,
    /// 表头差异提示
    CsvHeaderDiff,
    /// 两个 CSV 完全相同
    CsvIdentical,
    /// 非法分隔符: {}
    CsvBadDelimiter,
    /// CSV 统计: {} 相同行, {} 仅左侧, {} 仅右侧, {} 修改
    SummaryCsv,
    // ---- CsvTab（P29 表格 GUI）----
    /// CSV: {} ↔ {}
    CsvTitle,
    /// 主键
    CsvKeyCol,
    /// 分隔符
    CsvDelimiter,
    /// 行号对齐
    CsvRowAlign,
    /// 全部
    CsvFilterAll,
    /// 仅差异
    CsvFilterDiff,
    /// 仅左侧
    CsvFilterLeft,
    /// 仅右侧
    CsvFilterRight,
    /// 仅修改
    CsvFilterModified,
    /// 仅相同
    CsvFilterSame,
    /// 复制单元格至右侧（P37-1c）
    CopyCellRight,
    /// 隐藏相同列（P37-1c）
    HideSameCols,
    /// 列宽自适应（P37-1c）
    FitColumns,
    /// 删除行（P37-1l）
    CsvDeleteRow,
    /// 插入行（P37-1l）
    CsvInsertRow,
    /// 删除列（P37-1l）
    CsvDeleteCol,
    /// 插入列（P37-1l）
    CsvInsertCol,
    /// 修改单元格（P37-1l）
    CsvEditCell,
    /// 统计: {} 复制, {} 删除, {} 跳过, {} 冲突, {} 错误
    SummarySync,
    /// [COPY]   {} -> {}
    TagCopy,
    /// [DELETE] {}
    TagDelete,
    /// [SKIP]   {} ({})
    TagSkip,
    /// [CONFLICT] {} (两侧同时修改且无法判定新者，跳过)
    TagConflict,
    /// 目标侧较新
    ReasonDstNewer,
    /// 仅存在于目标侧
    ReasonDstOnly,

    // ---- GUI 通用 ----
    /// 关闭
    Close,
    /// 错误
    Error,
    /// 提示
    Hint,
    /// 保存
    Save,
    /// Ctrl+S 保存
    SaveHint,
    /// 取消
    Cancel,
    /// 重新加载
    Reload,
    /// 左侧（编辑侧名）
    SideLeft,
    /// 右侧（编辑侧名）
    SideRight,
    /// 已保存 {}
    Saved,
    /// 保存失败: {}
    SaveFailed,

    // ---- DiffTab ----
    /// Diff: {} ↔ {}（标签标题）
    DiffTitle,
    /// Hex: {} ↔ {}（二进制对比标签标题）
    HexTitle,
    /// 二进制文件，已切换十六进制对比视图
    HexModeHint,
    /// P37-1d：地址格式 Hex
    HexAddrHex,
    /// P37-1d：地址格式 Dec
    HexAddrDec,
    /// P37-1d：值格式 字节（逐字节）
    HexValRaw,
    /// P37-1d：值格式 小尾序
    HexValLittle,
    /// P37-1d：值格式 大端序
    HexValBig,
    /// P37-1d：显示字节地址
    HexShowAddr,
    /// 打开左侧…
    OpenLeft,
    /// 打开右侧…
    OpenRight,
    /// P51-5：打开左侧文件（工具栏 hover/右键）
    OpenLeftFile,
    /// P51-5：打开右侧文件（工具栏 hover/右键）
    OpenRightFile,
    RecentFiles,
    /// P51-5：复制左侧路径（右键菜单）
    CopyLeftPath,
    /// P51-5：复制右侧路径（右键菜单）
    CopyRightPath,
    /// P51-5：重新加载 (F5)（工具栏 hover）
    ReloadHint,
    /// P51-5：删除会话（主页会话列表）
    DeleteSession,
    /// P51-5：行数（信息弹窗）
    LineCount,
    /// P51-5：打开所在位置（左）
    RevealLeft,
    /// P51-5：打开所在位置（右）
    RevealRight,
    /// P51-5：系统打开（左）
    SystemOpenLeft,
    /// P51-5：系统打开（右）
    SystemOpenRight,
    /// P51-5：请先生成计划
    PlanFirst,
    /// P51-5：没有可复制的差异文件
    NoDiffToCopy,
    /// P51-5：没有可删除的差异文件
    NoDiffToDelete,
    /// P51-5：无法读取系统剪贴板（非文本内容或不可用）
    ClipboardUnavailable,
    /// 复制到右侧（P35-A1：把当前差异块左侧内容复制到右侧）
    CopyToRight,
    /// 复制到左侧（P35-A1：把当前差异块右侧内容复制到左侧）
    CopyToLeft,
    /// 复制行到右侧（P56-4：BC Edit>Copy Line to Right，复制当前行到右侧）
    CopyLineRight,
    /// 复制行到左侧（P56-4：BC Edit>Copy Line to Left，复制当前行到左侧）
    CopyLineLeft,
    /// 交换左右两侧（P35-A2：BC Swap Sides）
    SwapSides,
    /// P37-1f：立即同步（BC Sync Now）
    SyncNow,
    /// P37-1f：独自离开（BC Leave Alone，同步跳过）
    LeaveAlone,
    /// P37-1f：已独自离开（点击取消）
    LeaveAloneOn,
    /// P37-1f：批量复制→左
    CopyBatchToLeft,
    /// P37-1f：批量删除左侧
    DeleteBatchLeft,
    /// P51-2：选中项数（状态栏）
    StatsSelected,
    /// 忽略空白
    IgnoreWs,
    /// 显示空白符（P35-A4：空格→·、制表符→→）
    VisibleWs,
    /// P37-1g：文本编辑标题
    TextEditTitle,
    /// P37-1g：打开文件…
    OpenFile,
    /// P37-1g：保存文件
    SaveFile,
    /// P37-1g：转换-Trim 行尾空白
    ConvertTrim,
    /// P42-1：转换文件（菜单标题）
    ConvertFile,
    /// P42-3：标尺（字符列标尺）
    ShowRuler,
    /// P42-4：图例
    MenuLegend,
    /// P42-4：日志
    MenuLog,
    /// P42-4：工具栏
    MenuToolbar,
    /// P43-1：后退
    MenuBack,
    /// P43-1：前进
    MenuForward,
    /// P43-1：上一层
    MenuUpLevel,
    /// P43-1：比较父文件夹
    MenuCompareParent,
    /// P43-2：选择选择内容
    #[allow(dead_code)] // P43-2 批次使用
    MenuSelectSelection,
    /// P43-2：把选择内容和剪贴板比较
    #[allow(dead_code)] // P43-2 批次使用
    MenuSelectionToClipboard,
    /// P43-3：下一替换
    #[allow(dead_code)] // P43-3 批次使用
    MenuNextReplace,
    /// P43-3：上一替换
    #[allow(dead_code)] // P43-3 批次使用
    MenuPrevReplace,
    /// P43-3：下一差异文件
    #[allow(dead_code)] // P43-3 批次使用
    MenuNextDiffFile,
    /// P43-3：上一差异文件
    #[allow(dead_code)] // P43-3 批次使用
    MenuPrevDiffFile,
    /// P57-3：复制文件到右边并打开下一个差异（BC Search）
    CopyToRightAndNextDiff,
    /// P43-4：合并文件
    #[allow(dead_code)] // P43-4 批次使用
    MenuMergeFiles,
    /// P43-4：和输出比较
    #[allow(dead_code)] // P43-4 批次使用
    MenuCompareWithOutput,
    /// P43-5：信息
    #[allow(dead_code)] // P43-5 批次使用
    MenuInfo,
    /// P37-1g：转换-Tabs to Spaces
    ConvertTabs,
    /// P37-1g：转换-行尾 CRLF
    ConvertCrlf,
    /// P37-1g：转换-行尾 LF
    ConvertLf,
    /// P37-1g：语法高亮
    TextEditSyntax,
    /// P37-1g：状态栏 {} | {} 行 | {} 字符
    TextEditStatus,
    /// P37-1h：补丁标题
    PatchTitle,
    /// P37-1h：应用补丁
    ApplyPatch,
    /// P37-1h：已应用补丁到 {}
    PatchApplied,
    /// P37-1h：新增 {}
    PatchAdded,
    /// P37-1h：删除 {}
    PatchRemoved,
    /// P37-1i：文件夹合并标题
    FolderMergeTitle,
    /// P37-1i：生成计划
    GeneratePlan,
    /// P37-1i：执行合并
    ExecuteMerge,
    /// P37-1i：选择输出目录…
    MergeOut,
    /// P37-1i：复制 {} / 合并 {} / 删除 {} / 冲突 {}（统计）
    MergeStats,
    /// P37-1i：冲突
    PlanConflict,
    /// P37-1k：切换书签（编号 0-9）
    ToggleBookmark,
    /// P37-1k：转到书签
    GoToBookmark,
    /// P37-1k：清除书签
    ClearBookmarks,
    /// P37-1k：图片元数据
    ImgMetadata,
    /// 忽略行尾空白
    IgnoreTrailing,
    /// 忽略大小写
    IgnoreCase,
    /// 自动换行（A8）
    WordWrap,
    /// ✏️ 编辑左侧
    EditLeft,
    /// ✏️ 编辑右侧
    EditRight,
    /// 搜索 (Ctrl+F, Enter 下一个, Esc 清除)
    SearchHint,
    /// 上一个匹配
    PrevMatch,
    /// 下一个匹配
    NextMatch,
    /// 行号 (Ctrl+G)
    GotoHint,
    /// 跳转
    Goto,
    /// 差异 {} / {}
    DiffCount,
    /// F7 下一个差异
    NextDiff,
    /// Shift+F7 上一个差异
    PrevDiff,
    /// 打开两个文件开始并排对比\n...
    DiffEmptyHint,
    /// 或拖入文件/目录到对应侧（空会话）
    DragHint,
    /// 相同 {}
    StatSame,
    /// 删除 {}
    StatDelete,
    /// 插入 {}
    StatInsert,
    /// 修改 {}
    StatReplace,
    /// {}  ↔  (未打开右侧)
    NotOpenRight,
    /// (未打开左侧)  ↔  {}
    NotOpenLeft,

    // ---- DirTab ----
    /// 目录: {} ↔ {}
    DirTitle,
    /// 刷新
    Refresh,
    /// 内容比对(哈希)
    ContentHash,
    /// 显示所有（P35-A3：视图过滤）
    ShowAll,
    /// 仅显示差异
    OnlyDiff,
    /// 显示相同
    ShowSame,
    /// 显示上下文（P35-A3：差异行+前后 N 行）
    ShowContext,
    /// 包含 glob（逗号分隔）
    IncludeGlob,
    /// 排除 glob（逗号分隔）
    ExcludeGlob,
    /// 应用过滤
    ApplyFilter,
    /// 相同 {} / 仅左 {} / 仅右 {} / 不同 {}
    DirStats,
    /// 无差异文件（或目录为空）\n↑↓ 选择 · ← → 折叠/展开 · Enter 打开
    NoDiff,
    /// 选择左右两个目录开始对比（或拖入目录）
    DirEmpty,
    /// 打开左侧目录…
    OpenLeftDir,
    /// 打开右侧目录…
    OpenRightDir,

    // ---- MergeTab ----
    /// 合并: {} ↔ {} ↔ {}
    MergeTitle,
    /// 保存合并结果…
    SaveMerged,
    /// 实时预览
    LivePreview,
    /// 冲突 {} 处
    ConflictsCount,
    /// F7 下一冲突
    NextConflict,
    /// Shift+F7 上一冲突
    PrevConflict,
    /// 取左侧
    TakeLeft,
    /// 取右侧
    TakeRight,
    /// 取 BASE
    TakeBase,
    /// 采用左边然后右边（顺序合并，P37-1）
    TakeLeftThenRight,
    /// 采用右边然后左边（顺序合并，P37-1）
    TakeRightThenLeft,
    /// 清除当前冲突并跳下一冲突区段（BC Clear Conflict Section, Next）
    ClearConflictNext,
    /// 下一差异（MergeTab，区别于 DiffTab 的 NextDiff）
    MergeNextDiff,
    /// 上一差异（MergeTab）
    MergePrevDiff,
    /// 下一处采用左侧
    NextLeftTaken,
    /// 上一处采用左侧
    PrevLeftTaken,
    /// 下一处采用右侧
    NextRightTaken,
    /// 上一处采用右侧
    PrevRightTaken,
    /// 未解决（默认取左）
    ResAuto,
    /// 已解决
    Resolved,
    /// 合并结果预览
    MergePreview,
    /// {} 行
    MergeLines,
    /// ⚠ {} 处冲突未解决（输出含冲突标记）
    MergeUnresolved,
    /// ✓ 全部冲突已解决
    MergeAllResolved,
    /// 打开 BASE…
    OpenBase,
    /// duetdiff gui --merge BASE LEFT RIGHT\n或打开三路合并
    MergeEmpty,
    /// 已保存 {}（未解决冲突 {} 处，输出 git 风格冲突标记）
    MergeSaved,

    // ---- 主窗口 ----
    /// 📁 打开文件对比…
    MenuOpenFiles,
    /// 📂 目录对比…
    MenuOpenDir,
    /// 🔀 三路合并…
    MenuOpenMerge,
    /// 🐙 Git
    MenuGit,
    /// 关闭标签页
    CloseTab,
    /// 新建并排 Diff 标签
    NewDiffTab,
    /// 主题:
    Theme,
    /// 系统
    ThemeSystem,
    /// 深色
    ThemeDark,
    /// 浅色
    ThemeLight,
    /// 语言:
    Language,

    // ---- P33：标准菜单栏（对标 BC Session/File/Edit/Search/View/Tools/Help）----
    /// 会话
    MenuSession,
    /// 文件
    MenuFile,
    /// 编辑
    MenuEdit,
    /// 搜索
    MenuSearch,
    /// 视图
    MenuView,
    /// 工具
    MenuTools,
    /// 帮助
    MenuHelp,
    /// 对齐方式...（⌘A）
    MenuAlign,
    /// 增加缩进（]）
    MenuIndentIncrease,
    /// 减少缩进（[）
    MenuIndentDecrease,
    /// 使用选择内容进行查找（⌘E）
    MenuFindSelection,
    /// 采用左边（冲突，⇧←）
    MenuTakeLeft,
    /// 采用中心（冲突）
    MenuTakeCenter,
    /// 采用右边（冲突，⇧→）
    MenuTakeRight,
    /// 采用左边然后右边（⌘B）
    MenuTakeLeftThenRight,
    /// 采用右边然后左边（⇧⌘B）
    MenuTakeRightThenLeft,
    /// 打开会话（⌥⌘O）
    MenuOpenSession,
    /// 重新比较文件（⌘R）
    MenuRecompare,
    /// 已锁定（会话锁定防编辑）
    MenuLocked,
    /// 打开方式
    MenuOpenWith,
    /// 在查找器中显示
    MenuRevealInFinder,
    /// 保存文件为...（⌘⇧S）
    MenuSaveFileAs,
    /// 导出设置...
    MenuExportSettings,
    /// 导入设置...
    MenuImportSettings,
    /// 恢复出厂默认...
    MenuResetDefaults,
    /// 编辑文本文件
    MenuEditTextFile,
    /// 查看补丁...
    MenuViewPatch,
    /// 行号（开关）
    MenuLineNumbers,
    /// 语法加亮（开关）
    MenuSyntaxHighlight,
    /// 文件信息（开关）
    MenuFileInfo,
    /// hex 显示全部（过滤，1）
    HexFilterAll,
    /// hex 显示差异（过滤，2）
    HexFilterDiff,
    /// hex 显示相同（过滤，3）
    HexFilterSame,
    /// hex 边并排布局
    HexLayoutSideBySide,
    /// hex 上-下布局
    HexLayoutTopBottom,
    /// 总是显示文件夹（DirTab）
    DirShowAllDirs,
    /// 仅比较文件（DirTab）
    DirOnlyFiles,
    /// 加载工作空间（会话菜单）
    MenuLoadWorkspace,
    /// 保存工作空间为...
    MenuSaveWorkspaceAs,
    /// 排序...
    MenuSort,
    /// 升序
    SortAscending,
    /// 降序
    SortDescending,
    /// 查找文件名...（DirTab ⌘F）
    MenuFindFileName,
    /// 在多个文件中查找...（TextEdit ⌘⇧F）
    MenuFindInFiles,
    /// 采用左边的行（行级，⌥⇧←）
    MenuTakeLeftLine,
    /// 采用中心行（行级）
    MenuTakeCenterLine,
    /// 采用右边行（行级，⌥⇧→）
    MenuTakeRightLine,
    /// 显示全部（文件夹合并过滤，1）
    MergeFilterAll,
    /// 显示更改（2）
    MergeFilterChanged,
    /// 显示冲突（3）
    MergeFilterConflict,
    /// 显示左边变化（4）
    MergeFilterLeftChanged,
    /// 显示右边变化（5）
    MergeFilterRightChanged,
    /// 显示可合并（6）
    MergeFilterMergeable,
    /// 显示未变化项（7）
    MergeFilterUnchanged,
    /// 过滤（视图菜单分组标签）
    MenuFilter,
    /// 显示独有（DirTab）
    DirFilterOrphans,
    /// 显示不独有
    DirFilterNonOrphans,
    /// 差异但无独有项
    DirFilterDiffNoOrphans,
    /// 显示左边较新和左边独有项
    DirFilterLeftNewerOrOrphan,
    /// 显示右边较新和右边独有项
    DirFilterRightNewerOrOrphan,
    /// 重置差异偏移（ImageTab）
    ImgResetOffset,
    /// 比较元数据（ImageTab）
    ImgCompareMeta,
    /// 窗口
    MenuWindow,
    /// 选择下一个标签页
    MenuNextTab,
    /// 选择上一个标签页
    MenuPrevTab,
    /// 最小化
    MenuMinimize,
    /// 关闭所有窗口
    MenuCloseAllWindows,
    /// P65：窗口菜单 移动标签页到新窗口
    MenuMoveTabToWindow,
    /// P65：窗口菜单 合并所有窗口
    MenuMergeAllWindows,
    /// 关闭标签页（⌘W）
    MenuCloseTab,
    /// 关闭其它标签页（⇧⌘W）
    MenuCloseOtherTabs,
    /// 新建文本对比
    MenuNewText,
    /// 新建图片对比
    MenuNewImage,
    /// P37-1e：图片差异模式 精确
    ImgModeExact,
    /// P37-1e：图片差异模式 容差
    ImgModeTolerance,
    /// P37-1e：图片差异模式 不匹配范围
    ImgModeMismatch,
    /// P37-1e：图片差异模式 混合
    ImgModeMixed,
    /// P37-1e：容差阈值
    ImgTolerance,
    /// P37-1e：最小差异块面积
    ImgMinArea,
    /// P37-1e：顺时针旋转
    ImgRotateCw,
    /// P37-1e：逆时针旋转
    ImgRotateCcw,
    /// P37-1e：水平翻转
    ImgFlipH,
    /// P37-1e：垂直翻转
    ImgFlipV,
    /// P37-1e：重置变换
    ImgResetTransform,
    /// 新建表格比较
    MenuNewCsv,
    /// 16 进制比较
    MenuNewHex,
    /// 保存会话
    MenuSaveSession,
    /// 打开左侧
    MenuOpenLeft,
    /// 打开右侧
    MenuOpenRight,
    /// 打开云盘
    MenuOpenCloud,
    /// 剪贴板→左
    MenuClipLeft,
    /// 剪贴板→右
    MenuClipRight,
    /// 撤销
    MenuUndo,
    /// 重做
    MenuRedo,
    /// P65：剪切（BC 编辑菜单 ⌘X）
    MenuCut,
    /// P65：复制（⌘C）
    MenuCopy,
    /// P65：粘贴（⌘V）
    MenuPaste,
    /// P65：删除（无快捷键）
    MenuDelete,
    /// 查找
    MenuFind,
    /// 下一差异
    MenuNextDiff,
    /// 上一差异
    MenuPrevDiff,
    /// P38-1d：下一个编辑（编辑导航）
    MenuNextEdit,
    /// P38-1d：上一个编辑（编辑导航）
    MenuPrevEdit,
    /// 重新加载
    MenuReload,
    /// 统计栏
    MenuStats,
    /// 缩略图
    MenuThumb,
    /// 外部工具
    MenuExternal,
    /// 关于
    MenuAbout,
    /// 快捷键
    MenuShortcuts,
    /// P39-2a：新建标签页
    MenuNewTab,
    /// P39-2a：新建窗口
    MenuNewWindow,
    /// P39-2a：设置…
    MenuSettings,
    /// P39-2a：清除会话
    MenuClearSession,
    /// P39-2a：设置对话框标题
    SettingsTitle,
    PrefStartup,
    PrefTabs,
    PrefAppearance,
    PrefRules,
    PrefFiles,
    PrefConfig,
    PrefAdjacent,
    PrefChild,
    PrefCloseLast,
    PrefFirst,
    PrefAdvance,
    PrefCycle,
    PrefContext,
    PrefNewOnly,
    PrefDetect,
    PrefAuto,
    PrefRestart,
    SessionRules,
    SaveOtherTabs,
    EditBothSides,
    EditLeadingTabs,
    EditLineEndings,
    EditSelectFiles,
    EditFullRefresh,
    EditSelectBlock,
    EditToggleConflict,
    EditNextConflict,
    EditCopyCellLeft,
    EditCopyCellRight,
    EditRowBefore,
    EditRowAfter,
    EditColBefore,
    EditColAfter,
    DefaultRules,
    ImportSettings,
    ExportSettings,
    ResetSettings,
    HomeTab,
    NewSession,
    SavedSessions,
    NoSavedSessions,
    HomeDrop,
    SessionSync,
    MoreTools,
    CompareMenu,
    QuitApp,
    NoResults,
    DiffBlocks,
    UnsavedChanges,
    PickBoth,
    Comparing,
    RemoveBlockLeft,
    RemoveBlockRight,
    /// P39-2a：忽略空白
    SettingsIgnoreWs,
    /// P39-2a：忽略行尾空白
    SettingsIgnoreTrail,
    /// P39-2a：忽略大小写
    SettingsIgnoreCase,
    /// P39-2a：忽略行尾 CR/LF
    SettingsIgnoreCrlf,
    /// P39-2a：编码
    SettingsEncoding,
    /// P39-2a：大小上限（MB）
    SettingsMaxSize,
    /// P39-2a：转到行…
    MenuGotoLine,
    /// P39-2a：查找下一
    MenuFindNext,
    /// P39-2a：查找上一
    MenuFindPrev,
    /// P39-2c：报告…（⌘P）
    MenuReport,
    /// P39-2c：下一差异部分（区块级跳转）
    MenuNextSection,
    /// P39-2c：上一差异部分
    MenuPrevSection,
    /// P39-2c：报告已保存: {}
    ReportSaved,
    /// P39-2c：保存当前会话
    SessionSaveCurrent,
    /// P39-2c：会话名
    SessionName,
    /// P39-2d：细节（视图菜单子菜单）
    MenuDetail,
    /// P39-2d：文本细节
    DetailText,
    /// P39-2d：16进制细节
    DetailHex,
    /// P39-2d：对齐方式细节
    DetailAlign,
    /// P39-2d：布局
    MenuLayout,
    /// P39-2d：边并排
    LayoutSideBySide,
    /// P39-2d：上-下
    LayoutTopBottom,
    /// P39-2d：网页
    LayoutWeb,
    /// P39-2d：书签
    MenuBookmark,
    /// P39-2d：切换书签
    MenuToggleBookmark,
    /// P39-2d：转到书签
    MenuGotoBookmark,
    /// P39-2d：清除书签
    MenuClearBookmarks,
    /// P39-2e：替换…（⇧⌘F）
    MenuReplace,
    /// P39-2e：忽略不重要差异
    IgnoreMinor,
    /// P39-2e：保存快照
    MenuSnapshot,
    /// P39-2e：比较文件使用（视图切换）
    MenuCompareUsing,
    /// P41-1：展开全部
    MenuExpandAll,
    /// P41-1：折叠全部
    MenuCollapseAll,
    /// P41-2：仅左侧较新
    ViewLeftNewer,
    /// P41-2：仅右侧较新
    ViewRightNewer,
    /// P41-3：选择较新项
    MenuSelectNewer,
    /// P41-3：选择独有项
    MenuSelectOrphans,
    /// P41-3：反向选择
    MenuInvertSelection,
    /// P41-3：全选
    MenuSelectAll,
    /// P41-3：取消选择
    MenuSelectNone,

    // ---- P32-A7：会话类型起始页 ----
    /// 文本对比
    SessionText,
    /// 并排文本差异
    SessionTextDesc,
    /// 文件夹对比
    SessionDir,
    /// 目录与文件差异
    SessionDirDesc,
    /// 三路合并
    SessionMerge,
    /// BASE/LEFT/RIGHT 冲突解决
    SessionMergeDesc,
    /// 图片对比
    SessionImage,
    /// 像素级差异叠加
    SessionImageDesc,
    /// 表格比较
    SessionCsv,
    /// 行级表格对比
    SessionCsvDesc,
    /// P43-6：媒体比较
    SessionMedia,
    /// P43-6：音视频元数据对比
    SessionMediaDesc,
    /// Git 集成
    GitTitle,
    /// 把 bcr 作为 git difftool / mergetool（写入 ~/.gitconfig）：
    GitDesc,
    /// 📋 复制配置
    GitCopy,
    /// 使用：
    GitUsage,
    /// 退出码与 git 兼容（0=无差异/无冲突，1=有差异/冲突，2=错误）
    GitExit,
    /// DuetDiff GUI — 并排 Diff / 目录对比 / 三路合并\n\n打开文件对比，或将文件/目录拖入窗口
    MainHint,
    /// DuetDiff — 对比工具
    WinTitle,
    /// bcr: GUI 启动失败: {}
    GuiFail,
}

/// 当前语言（全局，Atomic 免锁）
static CURRENT: AtomicU8 = AtomicU8::new(Lang::Zh as u8);

/// 设置全局语言
pub fn set_lang(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

/// 读取全局语言
pub fn current() -> Lang {
    let v = CURRENT.load(Ordering::Relaxed);
    Lang::ALL.get(v as usize).copied().unwrap_or(Lang::Zh)
}

/// 当前语言下的翻译
pub fn t(key: Key) -> &'static str {
    translate(current(), key)
}

/// 翻译并填入参数（模板用 {} 占位，按序替换）
///
/// 例：`fmt(Key::CannotRead, &[&left, &err])`
pub fn fmt(key: Key, args: &[&str]) -> String {
    let mut s = t(key).to_string();
    for a in args {
        s = s.replacen("{}", a, 1);
    }
    s
}

include!("i18n_tables.rs");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lang_parse_all_codes() {
        assert_eq!(Lang::parse("zh"), Some(Lang::Zh));
        assert_eq!(Lang::parse("zh-CN"), Some(Lang::Zh));
        assert_eq!(Lang::parse("en"), Some(Lang::En));
        assert_eq!(Lang::parse("de"), Some(Lang::De));
        assert_eq!(Lang::parse("ja"), Some(Lang::Ja));
        assert_eq!(Lang::parse("ko"), Some(Lang::Ko));
        assert_eq!(Lang::parse("es"), Some(Lang::Es));
        assert_eq!(Lang::parse("pt"), Some(Lang::Pt));
        assert_eq!(Lang::parse("ar"), Some(Lang::Ar));
        assert_eq!(Lang::parse("ru"), Some(Lang::Ru));
        assert_eq!(Lang::parse("fr"), Some(Lang::Fr));
        assert_eq!(Lang::parse("xx"), None);
        assert_eq!(Lang::parse(""), None);
        // 大小写不敏感
        assert_eq!(Lang::parse("EN"), Some(Lang::En));
        assert_eq!(Lang::parse("Ja_JP"), Some(Lang::Ja));
    }

    #[test]
    fn lang_code_roundtrip() {
        for l in Lang::ALL {
            assert_eq!(Lang::parse(l.code()), Some(l));
        }
    }

    #[test]
    fn native_names_nonempty() {
        for l in Lang::ALL {
            assert!(!l.native_name().is_empty());
        }
    }

    #[test]
    fn every_key_has_all_languages() {
        // 宏生成穷尽 match，编译期已保证完整性；这里做运行时抽查
        let keys = [
            Key::CannotRead,
            Key::SummaryCompare,
            Key::TagConflict,
            Key::OpenLeft,
            Key::DiffEmptyHint,
            Key::MergeSaved,
            Key::MainHint,
        ];
        for lang in Lang::ALL {
            for k in keys {
                let s = translate(lang, k);
                assert!(!s.is_empty(), "{:?} 缺少 {:?} 翻译", lang, k);
            }
        }
    }

    #[test]
    fn translations_differ_between_languages() {
        // 抽查：OpenLeft 在至少两个语言中不同
        let zh = translate(Lang::Zh, Key::OpenLeft);
        let en = translate(Lang::En, Key::OpenLeft);
        assert_ne!(zh, en);
        // 模板占位符保留
        let zh_fmt = translate(Lang::Zh, Key::CannotRead);
        assert!(zh_fmt.contains("{}"));
    }

    #[test]
    fn fmt_substitutes_placeholders() {
        set_lang(Lang::Zh);
        assert_eq!(
            fmt(Key::CannotRead, &["a.txt", "not found"]),
            "无法读取 a.txt: not found"
        );
        set_lang(Lang::En);
        assert_eq!(
            fmt(Key::CannotRead, &["a.txt", "not found"]),
            "cannot read a.txt: not found"
        );
        // 多占位符
        assert_eq!(
            fmt(Key::SummaryCompare, &["1", "2", "3", "4"]),
            "summary: 1 same, 2 left-only, 3 right-only, 4 differ"
        );
        // 恢复默认
        set_lang(Lang::Zh);
    }

    #[test]
    fn current_defaults_to_zh() {
        set_lang(Lang::Zh);
        assert_eq!(current(), Lang::Zh);
        assert_eq!(t(Key::Close), "关闭");
    }
}

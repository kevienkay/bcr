# Changelog

DuetDiff（原 bcr）是一款文件比较、合并与目录同步工具。本文件遵循
[Keep a Changelog](https://keepachangelog.com/zh-CN/1.0.0/) 格式，
版本号遵循 [SemVer](https://semver.org/lang/zh-CN/)。

## [Unreleased]

### 桌面比较与编辑

- 设置新增覆盖前备份和删除时移入系统回收站。批量修改同一可写归档时，首次写入前备份整个归档。
- 文件夹比较可记住指定文件对或同类查看器的文本、表格规则。应用规则或保存子文件后，父目录会重新比较磁盘内容。表格按列名对齐支持忽略大小写和空白的唯一匹配。
- 十六进制逐字节视图支持点击字节后直接输入、跨行移动、剪切、粘贴及撤销重做。
- Windows EXE、DLL、MUI 比较新增文件版本、产品版本和按语言分组的字符串资源。

- 文件夹新增 Unicode 等价名称配对，同步会检查重名冲突。Windows 本地复制可选保留 DACL 和 NTFS 短名称，应用清单声明按显示器调整 DPI。
- 文本及 HEX 支持保存到可写归档和远程目录，写入前后核对内容。OneDrive、Dropbox 可选择将刷新令牌保存到系统凭据库。
- 文件格式可定义按会话选择的语法元素和本地反向转换程序。新增编辑器字号及蓝橙差异配色。
- 工作簿及 HTML 表格新增按名称配对的差异标签。HEX 支持跨行查找、变长替换及撤销。注册表新增可折叠的键树和实时子键定位。

## [0.4.0] - 2026-12-27

### DuetDiff 名称和图标

- 桌面主页、原生菜单、报告和三平台安装包启用 DuetDiff 名称与蓝橙双 D 图标。
- 新增主命令 `duetdiff`，保留 `bcr` 命令、现有配置与会话、Python 模块和环境变量。

### 各会话的编辑菜单

- macOS 原生“编辑”菜单随活动会话和当前选区更新。Windows 和 Linux 可通过窗口内的“编辑”菜单使用同一组命令。
- 文本增加对齐、隔离、成块或逐行复制、缩进、选区与剪贴板比较、行尾转换。文本合并支持从编辑菜单按块或按行采用来源、标记冲突及直接编辑合并结果。
- 文件夹比较、同步和合并增加树形展开、折叠及选择命令。表格和十六进制编辑加入撤销与重做，十六进制支持多选剪切和删除。

### GPUI 设置、会话与标签操作

- 设置窗口直接居中打开，支持分类搜索、方向键、Esc 和 ⌘W。新增启动工作空间、标签行为、文本编辑、差异导航、文件夹比较默认值与编码选项。设置和工作空间的导入、导出使用异步原生文件选择框。
- 文本比较、文件夹比较和同步增加“会话设置”。文本规则使用当前编辑内容重算。文件夹筛选先校验再应用，支持 `*.{rs,toml}` 等包含逗号的模式。
- 标签支持同窗拖动排序、中键关闭、右键菜单、关闭其它标签和自动滚动。macOS 会话菜单提供全部十二种会话入口，搜索与视图菜单新增常用操作。⌘G 和 ⇧⌘G 继续文本查找，F7 和 ⇧F7 跳转差异。
- [桌面指南](docs/P68-gpui-desktop.md) 说明各设置的生效范围和快捷键。

### 修复 macOS 文件导入崩溃

- 文件比较的左右路径选择、⌘O 打开文件、文本编辑/补丁及合并输入选择改用 GPUI 异步原生文件选择框。修复同步弹窗期间切换输入法导致 App 状态重复借用、程序终止的问题。
- 防止重复打开选择框，取消选择保持现有内容；替换未保存文件时通过异步确认保留放弃修改的检查。
- 新增两侧连续导入、取消、拒绝放弃修改及多文件打开回归。macOS 实机复现旧版崩溃，并验证修复版在选择框中切换输入法后可完成导入。

### GPUI 设置和差异操作

- 设置改为分区面板，提供三种主题预览、十种语言、默认比较规则和配置管理。支持 ⌘, 或 Ctrl+, 打开、Esc 关闭。调整了主页和窄窗口工具栏布局。
- 文本比较和补丁新增上下文筛选。并排文本比较可通过行旁箭头复制整块差异。修复筛选列表中选择相同行后仍可能复制上一差异的问题。
- 拖放、打开文件和文件夹内的文本比较沿用相应的忽略规则。交换左右时同步交换归档成员和隔离差异的文本。详见[桌面操作指南](docs/P68-gpui-desktop.md)。

### GPUI 默认桌面与高级操作迁移（P68–P69）

- 默认 GUI 切换为 GPUI 0.3 / GPUI Kit 1.0，旧 egui 界面保留为 `legacy-egui` 可选构建。
- 接入同步计划与执行、报告导出、CSV/HEX 编辑保存、图片高级操作、合并结果预览及多窗口。执行磁盘操作前核对计划，编辑保存检查外部变更。
- 会话保存恢复保留视图类型及选项，兼容原会话文件；修复逐行合并隐藏未解决冲突的问题，补齐采用动作撤销与重做。
- 默认构建 441 项测试、命令行验收 142 项通过；release 构建、Clippy、格式检查通过。macOS 实际验证 CSV 保存、合并撤销、报告导出、标签移动与窗口合并。范围和剩余差距见 [P69](docs/P69-gpui-migration.md)。

### BC 5.2.5 设计稿对齐（P65 · 编辑菜单标准动作接线 + 窗口菜单多窗口）

> 收口 P64 记录的最后 7 项菜单缺口（`design/BC菜单和状态栏/screens/menus.html` 画板①②）。

- **编辑菜单五项真实接线（剪切 ⌘X / 复制 ⌘C / 粘贴 ⌘V / 删除 / 全选 ⌘A）**：新增 `src/gui/edit_ops.rs`（纯函数：char 索引选区钳位 / 取值 / 替换 + arboard 剪贴板读写）与 `TextEditTab::apply_edit_op`——文本编辑会话的选区来自 `egui::TextEdit`（char 索引），动作改内容而非注入合成键，故可脱离输入事件单测；全选/替换后把选区与光标写回 `TextEditState` 并请求焦点（`sync_egui_cursor`），egui 里立刻可见
- **置灰规则（设计稿 `menus.grayedRules`）**：只读比较会话（Diff/Dir/Csv/Image/Media/Patch）与主页一律置灰；文本编辑会话（编辑模式，语法高亮预览时为只读渲染亦置灰）可用；新增 `menu_rules::clipboard_ops_enabled`，窗口内菜单栏与 macOS/Windows 原生菜单（muda，带 Accelerator）共用同一判定
- **撤销/重做路由修复**：此前窗口内菜单与原生菜单的撤销/重做只转发 `DiffTab`，文本编辑/合并会话里点撤销是**空操作**（菜单却按设计稿显示可用）；现按会话类型转发（Diff 行编辑 / TextEdit 文本 / Merge 冲突解决），`MergeTab` 新增解决动作撤销/重做栈（`push_snapshot`，上限 100 步，撤销后未解决冲突数与状态栏同步）
- **窗口菜单「移动标签页到新窗口」**：新增 CLI `--workspace <file>`（启动即载入工作空间）+ `DiffApp::move_tab_to_new_window`——把当前标签写成单标签工作空间（临时目录），启动新进程 `bcr gui --workspace <file>`，并在本窗口关闭该标签；未保存的内存态会话（文本编辑/补丁/文件夹合并）拒绝移动并给出提示
- **窗口菜单「合并所有窗口」**：新增 `src/gui/windows.rs` 窗口注册表（`~/.bcr-windows/window-<pid>.toml`，心跳 2 秒 / TTL 10 秒，`BCR_WINDOWS_DIR` 可覆盖，原子写）——每个 GUI 进程登记自己的可重建会话；合并时把对端会话在本窗口重建，**仅对「全部标签都可重建」的对端**写 `<pid>.merge` 退出请求（含未保存编辑缓冲区的窗口保持原样，避免丢内容）；空闲窗口每秒请求一次重绘以确保心跳与退出请求按时生效
- **多窗口置灰规则**：`menu_rules::move_tab_enabled` / `merge_windows_enabled`——单标签时两项都置灰（设计稿窗口菜单规则）；「移动」还要求当前标签有可重建的会话表示，「合并」要求存在心跳有效的对端窗口
- **顺带收敛**：`save_workspace` / `load_workspace` 改用统一的 `tab_session` / `tab_from_session`（工作空间与多窗口共用一份类型映射，现覆盖 diff/dir/merge/image/csv/media 六种会话往返）；窗口菜单「选择上一个/下一个标签页」快捷键文案对齐设计稿 ⇧⌘[ / ⇧⌘]
- **i18n**：新增 `MenuCut/MenuCopy/MenuPaste/MenuDelete/MenuMoveTabToWindow/MenuMergeAllWindows` 六键 × 10 语言
- **验收**：`cargo test` 657 全绿（基线 621，新增 36 条：纯函数 5、文本编辑会话 6、合并撤销 2、菜单规则 4、原生菜单映射 2、窗口注册表 6、应用级路由 3、kittest 交互 8）；`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 干净
- **真实 GUI 实测（macOS，AX + 辅助功能驱动 + 剪贴板回读）**：只读比较会话「剪切/复制/粘贴/删除/全选」全为 off、文本编辑会话全为 on；「编辑>全选」后 ⌘C 复制到整篇文件内容；「编辑>粘贴」把剪贴板追加进缓冲区；「编辑>全选 > 删除 > 粘贴」后读回仅剩粘贴内容（删除生效）；「编辑>剪切 > 撤销」内容恢复；窗口菜单在单标签时「移动标签页到新窗口/合并所有窗口」为 off，多标签时为 on；点击「移动标签页到新窗口」写出 `bcr-move-<pid>-1.toml` 并新起进程（源窗口标签 3→2）；点击「合并所有窗口」后对端窗口自行退出、源窗口标签 2→3
- **仍缺（已明确边界）**：① 合并会话（左/右/输出三栏）的这 5 项仍置灰——本实现左/右栏是「对齐后的绘制行」、无文本选区模型，输出栏按设计稿为只读（设计稿要求左右栏可编辑，需先补合并栏的文本编辑模型）；② 窗口菜单的「最小化全部 / 缩放 / 缩放全部 / 全部前移 / 在前面排列」为 macOS 系统级窗口项，未实现（画板①中为可用态，但不属于对比工具功能）

### BC 5.2.5 设计稿对齐（P60 · 菜单与状态栏）

- **设计稿入库**：`design/BC菜单和状态栏/`（8 张会话稿 + `menus.html` + `status-bar.html` + `交接/实现交接.md` + `交接/design-tokens.json`），作为 UI 对齐的唯一设计基准
- **Token 对齐（P0）**：新增布局阶梯（`ROW_H_LIST` 26 / `ROW_H_CODE` 20、菜单/标签/工具栏/状态栏高度、`MID_GAP` 26→22）；新增语义色 `menubar_hl` `#228EF4`、`menubar_disabled_fg`、`bg_status` `#DFE4EA`、`bg_sidebar`、`line_soft`、`status_cell_sep` `#C7CDD4`、`fg`/`fg2`、`bg_window` `#F0F4F5`
- **配色语义按设计稿（路线2）**：强调色 `#0078F0`、删除/仅左前景 `#E01E10`、仅左底 `#FDE0DF`、新增底 `#CCE1D8`（新增独立 `diff_ins_bg` token）、修改行两侧统一琥珀 `#FBF0C8`、文件夹四态「仅左红 / 仅右琥珀 / 已修改蓝 / 二进制紫」（`status_left/right/modified/binary` + 行底色）
- **状态栏两行分格（P2）**：`status_bar` 重构为两行 24px、格间 1px `#C7CDD4`、底 `#DFE4EA`；第 1 行通用（`✗ N 个差异部分` ｜ `☐ 忽略的不重要差异` ｜ 忽略摘要 ｜ 右对齐 `加载时间`），第 2 行沿用各视图明细
- **文件夹行四态底色（P2）**：DirTab 文件行按状态铺红/琥珀/蓝底（选中与 hover 优先）

### BC 5.2.5 设计稿对齐（P61 · 逐视图 P2）

- **difftab（文本比较）**：行高拆用 `ROW_H_CODE`(20)（上-下布局 ×2）；对侧缺行与文件末尾铺 45° 斜纹留白（`hatch_line`，间距 4px）；新增右侧 `MINIMAP_W`(76px) 差异小地图（每行色块内缩 16px / 圆角 2px，视口框 1px accent + 7% 填充，底部 9.5px「差异图」）
- **dirtab（文件夹比较）**：列头改 名称 / 大小 / 已修改 / 属性 四列；属性列显示 Unix 权限串（`mode_to_rwx`，非 Unix 或读失败降级为空串，不 panic）；列表行高 `ROW_H_LIST`(26)
- **csvtab（表格比较）**：新增列字母行（A…Z / AA…，行高 20）、行号左侧行状态槽（差异 ▶ / 相同 ■）、差异单元格描边；行高 26
- **imagetab / imgcmp（图片比较）**：遮罩改为 仅左 = `mask_left` #E13C32 / 仅右 = `mask_right` #FFC83C；画布底 `img_canvas` #292821；比较画布改为两侧并集，右图超出区域也参与统计与着色
- **mediatab / mediacmp（媒体比较）**：新增真实波形——WAV PCM 解码 + 每列 min/max 包络降采样折线，左右各一条；元数据表字段名弱色 + 差异值等宽高亮
- **mergetab（文本合并）**：记录输出路径 `last_save_path` 与未解决冲突数 `last_unresolved`
- **状态栏第二行收口**：图片（遮罩图例 · 差异像素占比 · 偏移）、媒体（波形差异区段 · 进度 · 模式）、合并（冲突数 · 已解决 n/N · 输出路径）三个视图的第 2 行字段统一并入 `mod.rs:status_bar`，移除三处 tab 内重复状态条，保证「单一两行状态栏」与设计稿一致
- **新增纯函数单测**：小地图色块生成、45° 斜纹线段、权限串与列字母（含 AA 边界）、WAV 解码与包络降采样、波形差异区段、冲突计数 / 已解决 / 输出路径文案

### BC 5.2.5 设计稿对齐（P62 · P3 收口）

- **深色主题同步**：P60 引入的差异/状态语义色（仅左红 · 仅右琥珀 · 已修改蓝 · 二进制紫）此前**无 dark 分支**，深色主题下会把浅色 pastel 当行底铺到深色行上（烧亮块）。本轮补齐 `bg_left_only / bg_modified_l·r / diff_ins_bg / status_left·right·modified·binary / (bg_only_left·right / bg_modified_row / bg_binary_row)` 共 12 个函数的 dark 分支，深色一律取**同语义半透明饱和色**（与 `hl_*` 家族同口径）；浅色分支保持设计稿采样值不变。
- **调用点透传**：`common.rs` 的 `bg_delete/bg_insert/bg_replace_l·r` 别名与 `status_color`、`theme::status_fg`，以及 `mod.rs`（图例与差异计数）、`difftab`（行底色 / hex 行）、`csvtab`（行底色 / 单元格描边）、`dirtab`（文件夹行四态底）、`mergetab`（`merge_row_bg`）、`patchtab`（行底色）共 14 处调用点改为按当前主题取色。
- **基准图刷新**：`ui_review/baseline-2026-09-12/`（无头快照 12 张 + `analyze.py` 分析），用于后续逐视图回归比对。
- **验证**：`cargo test` 615+4 全绿；`cargo fmt --check`；`cargo clippy --all-targets -- -D warnings`。客观核验——浅色快照仍含设计稿 pastel（`#FBF0C8` 5.6% / `#CCE1D8` 0.8%），深色快照已无任何浅色 pastel。

### BC 5.2.5 设计稿对齐（P63 · 布局常量接线）

- **布局常量接线**：`design-tokens.json` 的 `layout` 常量（`MENUBAR_H` 30 / `TABBAR_H` 40 / `TOOLBAR_H` 56 / `STATUSBAR_H` 48）此前只是 token 目录（带 `allow(dead_code)`），绘制代码从未引用。本轮接入 9 个视图的工具栏面板（`min_size`）+ 标签栏 + 窗口内菜单带 + 状态栏（`Frame::NONE` + `exact_size` + 行间距归零）。实测：标签栏 38→**39px**、工具栏 40→**55px**、状态栏 58→**48px**（皆与设计稿一致）。
- **坑**：`exact_size` 按外框裁剪内容（窄视口下工具栏按钮换行会裁掉搜索框，导致两条 uikit 用例失败），故工具栏用 `min_size`（下限=设计值、允许内容长高），只有内容固定为 2×24 的状态栏用 `exact_size`；`cfg` 属性只作用于单条语句，把 `#[cfg] Panel::top(..).show(..)` 拆成 `let` + `show` 两条时需各自标注。

### BC 5.2.5 设计稿对齐（P64 · 压缩包会话与菜单态核对）

- **修 hexview 越界 panic**（`fc5513a`）：`build_hex_rows` 用两侧较长者推进 `offset`，但取值时两侧共用同一 `offset`，短的另一侧在后续分块里已越界 → 比较任意两个**大小不同**的二进制文件都会 panic（实测 `gui pkg_v1.zip pkg_v2.zip`）。修法：取值前按各自长度钳位起始下标，补回归用例。
- **压缩包以文件夹会话打开**（`b5c9b03`，设计稿 folder-compare 画板②）：新增 `vfs::archive_spec`（本地归档路径 → `zip://`/`tar://`/`7z://` 规范，带单测）；GUI 两条文件路由（CLI + 拖拽）统一判定「两侧均为压缩包 → `DirTab`」；并补上 CLI 缺失的**媒体**判定（与拖拽路径对齐）。`DirTab::refresh` 在任一侧为虚拟后端时改走 `compare_vfs`（原先只走本地 `compare_dirs`，导致 `zip://` 扫不到内容、内容区空白）。实测：压缩包对现为文件夹会话，列头 名称/大小/已修改/属性，状态栏「✗ 5 个差异部分 · 相同1 删除1 插入1 修改3」。
- **菜单展开态核对**（`menus.html` 3 张画板）：以 AX（`kAXEnabledAttribute`）为权威 + 全屏截图（展开态经像素校验，差异率阈值 0.002）。实测**只读**比较会话「撤销/重做/补丁全选/目录全选」为 `off`、**合并**会话「编辑」菜单全部 `ON`，与 §5.1 规则一致。
- **已知缺口**（设计稿有、原生菜单未提供）：原始共 10 项。本轮补齐 3 项——`关闭标签页`(⌘W) / `关闭其它标签页`(⇧⌘W)（`181ce35`，会话菜单，单标签置灰）、`选择选择内容`（`dcb8778`，编辑菜单，只读会话置灰；同时把已存在但未注册的`选择内容和剪贴板比较`一并注册）。**仍缺 7 项**：`剪切 / 复制 / 粘贴 / 删除 / 全选`（5 项，需文本编辑能力：TextEditTab 用 `egui::TextEdit` 可通过注入 egui 事件实现；MergeTab 无选区模型，需先补）与 `移动标签页到新窗口 / 合并所有窗口`（2 项，需多窗口架构，当前 GUI 未使用 egui viewport）。
- **菜单展开态采集工具**：本轮临时工具在 `/tmp/bcrcmp/`（`bcrmenu`：AX dump / 真实鼠标点击展开 / ESC；`capture_menu.sh`：点击→全屏截图→像素校验→通过才落盘）。

### 正式安装流程（P59）

- **Windows MSI 完整化**：重写 `scripts/package-windows.ps1`——WiX 构建完整安装向导（License 页 + 目录选择 + 完成页）、开始菜单快捷方式、控制面板卸载入口（ARP 含 Manufacturer/HelpLink/图标）、perMachine 安装 + MajorUpgrade 自动升级；`build.rs` 用 winresource 把 `assets/bcr.ico` 嵌入 bcr.exe 资源节；zip 便携版保留
- **Linux 新增 rpm + AppImage**：`scripts/package-linux.sh` 新增 Fedora/RHEL 的 rpm（rpmbuild，含 .desktop + 图标）与跨发行版 AppImage（appimagetool，含 AppRun + .desktop + 图标）；deb/tar.gz 保留
- **release.yml 稳定性**：WiX 改官方 GitHub 直链 wix311-binaries.zip（弃 chocolatey）；Linux job 安装 rpmbuild + 下载 appimagetool；verify 矩阵 Windows 改验 MSI 静默安装、Linux 附加 rpm 内容 + AppImage 运行验证

### UI 精修美化（P51）

- **颜色系统收敛**：theme.rs 新增 25 个语义函数（`head_bg/gutter_bg/mid_bg/stat_*/folder_color/plan_*/img_*/banner_*` 等），收编 difftab/mod/dirtab/csvtab/mergetab/imagetab/mediatab/patchtab/foldermergetab/textedit/common 全部 ~70 处硬编码 Color32；统计色（difftab 底部 vs 全局状态栏）与错误色（三种 240,110,110/230,100,100/235,90,90）统一；移除 hex 死代码颜色
- **状态栏 BC 分区扩展**：Dir/Csv/Merge/Image/TextEdit/Patch/FolderMerge/Media 8 个 tab 全部改为「路径弱色 + 彩色统计（同绿/删红/增绿/改黄）+ 右对齐元数据」，对齐 DiffTab 既有分区；新增 StatsSelected i18n key（10 语言）
- **工具栏统一**：DiffTab 移除重复分隔符；CsvTab 刷新按钮加 ⟳ 图标；MergeTab 空状态打开 BASE/LEFT/RIGHT 加 📂 图标
- **菜单快捷键显示**：Session/File/Edit/Search/View/Window 菜单项加 `shortcut_text`（⌘T/⌘N/⌥⌘O/⌘R/⌘P/⌥⌘S/⌥⌘C/⌘,/⌘Z/⌘Y/⌘F/⇧⌘F/⌘G/⇧⌘G/⌘L/⌘E/⌘A/F5/F6/F7/⇧⌃↓↑/⌘]/⌘[/⌘M/⌘⇧W/⌘0-9/⇧L 等），按平台 macOS ⌘ 系 / Windows-Linux Ctrl 系
- **主页精修**：会话列表项 hover 高亮 + ✕ 删除按钮（持久化）；会话卡片网格按可用宽度自适应列数（原固定 4 列）
- **DiffTab 行 hover 高亮**：左右内容区叠加半透明弱色（与 DirTab 观感一致），SideBySide 与上-下布局同步
- **i18n 收敛**：工具栏 hover/右键菜单/提示文本 15 个硬编码中文转 i18n key（OpenLeftFile/OpenRightFile/CopyLeftPath/CopyRightPath/ReloadHint/DeleteSession/LineCount/RevealLeft/RevealRight/SystemOpenLeft/SystemOpenRight/PlanFirst/NoDiffToCopy/NoDiffToDelete/ClipboardUnavailable），覆盖 10 语言

### 修复（P50）

- **打开文件对比多选**：`打开文件对比` 改 `pick_files()` 多选——选 1 个立即显示在左侧（不再等两个文件才创建标签），选 2 个走双文件逻辑（图片/CSV 专用标签），≥3 个走三路合并（与拖拽一致）
- **浅色主题差异文字对比度**：差异前景色函数带 `dark` 参数，浅色主题改用深红/深绿/深黄（白底可读），深色主题保持原柔和色调；DiffTab/MergeTab/状态徽标全部调用点同步
- **拖放逻辑注入验证 3 例**：kittest 注入 `dropped_files`（自定义 `DroppedFile` 测试桩）验证单文件→DiffTab 左侧加载、双文件→左右加载、双目录→DirTab；确认 `handle_dropped` 逻辑层正常（真实拖放失败如复现属平台层，需真机验证）

### 自动化补强（P49）

- **P27 契约扩展新视图**：`bcr diff --json`（diff.v1，行号区间 ops）；`bcr hex --json`（hex.v1，差异行 + 统计）；新子命令 `bcr media`（media.v1，媒体字段级差异，CLI 与 GUI 同源自研容器头解析）
- **kittest 菜单真点验证 3 例**：驱动完整菜单栏，点击「会话 → 新建文本/文件夹/三路合并」验证对应标签创建

### UI 精修续（P48）

- **主页卡片 hover 动效**：animate_bool 动画插值 3px 上浮 + 阴影叠层模拟（兼容深浅主题），hover 平滑过渡
- **标签栏 BC 风格**：选中标签 Frame 高亮底色 + 圆角 6px + 内边距；关闭按钮颜色分层（hover 红 / 选中强色 / 普通弱色）
- **对话框统一**：设置/报告/信息/会话中心 default_size 对齐（460/460/460/560）+ inner_margin 14 统一边距

### 优化与 UI 精修（P47）

- **CI 稳定性根治**：Windows 构建依赖不再用 chocolatey（community.chocolatey.org 反复 499/504 超时导致 P45/P46 多次首轮失败）——cmake 用 windows-latest 预装（`C:\Program Files\CMake\bin` 入 PATH），nasm 从官方直链 zip 固定版本 2.16.03 下载解压
- **工具栏图标化**：DiffTab 打开左/右加 ◀/▶ 图标；TextEdit 打开/保存/转换加 📂/💾/✂/⇥/⏎/↲ 图标；Patch 打开加 📂 图标（Csv 以下拉为主、Merge/Media 已有图标）
- **Diff 状态栏 BC 分区**：路径弱色 | 行数 | 统计彩色（相同绿/仅左红/仅右绿/修改黄）| 编码·大小弱色右对齐

### 视图开关与导航补齐（P46，对标 BC 5.2.5 各视图视图/搜索/会话菜单）

- **TextEdit 视图开关**：行号/自动换行/文件信息（预览模式 gutter 行号条件化、编辑模式自动换行 desired_width 条件化——egui 0.36 无 wrap_mode API、TextEditStatus 文件信息条件化），View 菜单 TextEdit 分支 3 个 checkbox
- **PatchTab 差异导航**：diff_rows 集合（RowTag≠Equal）+ next/prev_diff（循环跳差异行）+ next/prev_diff_section（连续差异块合并取块首）+ jump_to 滚动定位；快捷键 ⇧⌥⌃↓/↑ 差异、⇧⌃↓/↑ 差异部分；Search 菜单 PatchTab 分支 4 项
- **hex 视图过滤与布局**：HexViewFilter（全部/差异/相同）+ HexViewLayout（边并排/上-下）枚举与字段；渲染可见索引过滤 + 上-下布局行高 2x；快捷键 1/2/3（hex 模式）；View 菜单 hex 分支过滤 3 项 + 布局 2 项
- **DirTab 结构选项**：总是显示文件夹（关闭时隐藏空目录）/仅比较文件（walk 跳过目录行）；View 菜单 DirTab 分支 2 个 checkbox（切换后 rebuild_tree）
- **文件夹同步视图 + 工作空间**：图例快捷键 ⇧L（纯 shift，输入框聚焦不触发）；DiffApp save_workspace/load_workspace（标签布局 TOML 持久化，WsFile 包装结构规避 toml 0.8 顶层数组 unsupported rust type，支持 diff/dir/merge/image/csv/media 重建）；Session 菜单 保存工作空间为.../加载工作空间

### 深层交互补齐（P45，对标 BC 5.2.5 各视图专属菜单）

- **文本合并行级采用**：⌥⇧←/→ 采用左/右行（MergeView BlockInfo 加 line_res 行级覆盖 + render_merged 行级优先输出；点击行记录 cur_line），Edit 菜单 MergeTab 分支加 采用左边的行/中心行/右边行
- **文件夹合并视图过滤**：1-7 快捷键 + View 菜单（全部/更改/冲突/左变/右变/可合并/未变化，MergeFilter 枚举 + 渲染可见索引过滤）
- **文件夹比较过滤扩展**：独有/不独有/差异但无独有/左较新+左独有/右较新+右独有（ViewFilter 5 新变体 + View 菜单 10 项）
- **图片比较补齐**：重置差异偏移（滚动归零+定位第一差异）、比较元数据弹窗（格式/尺寸/大小/帧数 左右对比，差异红色）
- **表格/HEX/补丁/文本编辑补齐**：CsvTab 在后面插入列；HEX 复制到右边 ⇧⌃→（当前差异行左侧字节写右侧文件 + .bak）；PatchTab 选择选择内容（第一差异块选为选区 + 蓝色高亮）；TextEdit 使用选择内容查找 ⌘E（选区文本填入查找框）

### 剩余差距补齐（P44，对标 BC 5.2.5 菜单树全量扫描）

- **窗口菜单**：选择下一/上一标签页（⌘]/⌘[，循环）、最小化（⌘M，ViewportCommand）、关闭所有窗口（⌘⇧W，清空标签回主页）
- **文本比较快捷键**：⌘A 对齐方式（当前差异块左侧行与右侧当前行对齐）、]/[ 增加/减少缩进（当前差异块 ±4 空格）、⌘E 使用选择内容进行查找（选区文本填入查找框并聚焦）
- **文本合并快捷键**：⇧←/⇧→ 采用左边/右边（块级）、⌘B 采用左边然后右边、⇧⌘B 采用右边然后左边、⌘⇧⌃↓/↑ 下一/上一冲突部分；Edit 菜单 MergeTab 分支冲突采用 5 项
- **会话/文件菜单补齐**：⌥⌘O 打开会话、⌘R 重新比较（Diff/Merge/Dir/FolderMerge/Csv 转发）、⌘⇧S 保存文件为（TextEdit 另存对话框）、已锁定（DiffTab 防编辑开关）、打开方式（系统应用打开/在查找器中显示，DiffTab 左右文件）
- **工具菜单补齐**：导出/导入设置（TOML 文件）、恢复出厂默认、编辑文本文件/查看补丁（TextEdit/PatchTab 入口）
- **视图开关 + 表格快捷键**：DiffTab 行号/语法加亮开关（View 菜单）；CsvTab ⇧⌃↩ 修改（预填选中单元格）、⌘⌥⌃↩ 前面插入行、⌥⌃↩ 后面插入行、排序对话框（选左右侧列 + 升/降序）
- **搜索补齐**：DirTab 查找文件名（⌘F，不区分大小写匹配基名 + 过滤面板输入框）、TextEdit 在多个文件中查找（⌘⇧F，默认当前文件目录）

### 导航/选区/媒体（P43，对标 BC 5.2.5 会话/编辑/搜索/视图）

- **DirTab 导航历史**：后退/前进/上一层/比较父文件夹（Session 菜单 DirTab 分支；navigate 首次调用把当前路径对入栈作历史起点，back 可回退；空会话不入栈）
- **DiffTab 文本选区**：当前差异块选为选区（蓝色高亮）→ 选择内容/把选择内容和剪贴板比较（Edit 菜单；选区文本写临时文件 → 右侧加载）；修复 P42-1 转换文件子菜单误入 DirTab 分支（改独立 DiffTab 分支）
- **替换导航**：下一/上一替换（Search 菜单，跳匹配 + 聚焦替换框）
- **差异文件导航**：下一/上一差异文件（DirTab，isize 取模循环跳 status≠Same 文件并选中+滚动）
- **会话菜单补齐**：合并文件（当前 Diff 左右文件进三路合并，BASE 留空）/ 和输出比较（FolderMerge 输出目录 vs 左侧开 DirTab）
- **信息弹窗**：Session>信息——按当前标签显示统计（Diff 编码/大小/行数/差异行、Dir 条目/统计、Merge 冲突/行、Image 帧/差异像素、Csv 行列、TextEdit 字符/行、Patch 标题、FolderMerge 输出、Media 差异字段）
- **媒体比较（简化版）**：mediacmp 自研容器头解析（WAV RIFF fmt 块→声道/采样率/位深/时长；MP3 帧头同步字→码率表估算时长；FLAC STREAMINFO→采样率/声道/位深/时长）+ 字段级对比；MediaTab 双栏元数据并排 + 差异字段红色标记 + 重新加载/交换两侧；主页第 9 张卡片 🎵 + Session 菜单新建媒体比较 + 拖放两文件自动识别（is_media_file 扩展名兜底）；状态栏显示差异字段数

### 交互模型对齐（P34，对标 BC 空会话 + 拖拽导入）

- **空会话入口**：首页卡片/菜单 Session 直接进空会话（Diff/Dir/Merge/Image/Csv），空面板分别打开左右侧（BASE/LEFT/RIGHT），不再强制一次选满文件
- **拖拽导入填充**：空会话中拖文件/目录自动填充对应侧（新增 `fill_empty_session`），空面板显示拖拽提示（DragHint）

### 文本对比核心交互（P35，对标 BC 命令参考）

- **复制差异块到另一侧（Copy to Other Side）**：工具栏 →/← 按钮 + 右键菜单置顶，重建目标侧全文 + 按原编码写回 + 撤销快照 + .bak 备份
- **交换左右两侧（Swap Sides）**：工具栏 ⇄ 按钮，支持双边/单侧/hex，撤销栈清空
- **视图过滤（Show All/Diff/Same/Context）**：工具栏下拉，渲染层过滤（差异行集合 + Context 上下文行）
- **显示空白符（Visible Whitespace）**：空格→·、制表符→→，语法高亮自动降级避免字节错位

### 文件夹对比交互补齐（P36，实测 BC 5.2.5）

- **交换两边（Swap Sides）**：工具栏 ⇄ 按钮（BC 会话菜单「交换两边」）
- **逐文件操作**：右键菜单复制到右侧/复制到左侧/删除右侧/删除左侧/排除（复用 SyncOp + execute_op；排除 = 会话级隐藏集合）
- **视图过滤快捷键**：1/2/3 切换显示全部/差异/相同（输入框聚焦不触发，不受列表空影响）

### 全视图对标补齐（P37，实测 BC 5.2.5 各视图菜单）

- **三路合并顺序合并（1a）**：Resolution 加 LeftThenRight/RightThenLeft（BC「采用左边然后右边/右边然后左边」），工具栏 ⇉/⇇ 按钮 + 解决状态绿标
- **三路合并导航（1b）**：清除冲突区段并跳下一（未解决默认取左）、差异导航（非 Context 块）、左/右采用导航（Next/Previous Left/Right Taken）；Search 菜单 MergeTab 分支
- **表格视图（1c）**：复制单元格至右侧（点击选中 + 写回右侧文件 + .bak 备份）、隐藏相同列、列宽自适应（RFC 4180 serialize_csv）
- **hex 地址与字节序格式（1d）**：地址列 hex/dec 切换与隐藏、值显示 逐字节/小尾/大端（4 字节分组 u32 解释）
- **图片视图（1e）**：旋转 90/180/270 + 水平/垂直翻转 + 重置变换；差异模式 精确/容差/不匹配范围/混合（RGB 曼哈顿距离 + 4 邻接孤立块过滤）
- **文件夹同步操作集（1f）**：立即同步（⚡ 一键生成计划并执行）、独自离开（Leave Alone 跳过同步、再点取消）、批量复制→左/批量删除左侧（镜像 →右/删右侧）
- **文本编辑视图（1g）**：独立单文件编辑器（BC Text Edit）——打开/保存（编码回写 + .bak）、撤销/重做、查找/替换、转换文件（Trim 行尾空白 / Tabs→空格 / CRLF↔LF 逐行保留行尾）、语法高亮预览 + 行号；CLI `--edit`
- **补丁视图（1h）**：unified diff 解析（---/+++/@@ hunk）→ 旧 vs 新双栏对比 + added/removed 统计 + 应用补丁写回目标（.bak 备份）；CLI `--patch`
- **文件夹合并 GUI（1i）**：三目录 BASE/LEFT/RIGHT + 输出（BC Folder Merge）——生成计划（build_merge3_plan）列表展示 copy/merge/conflict/delete 徽标 + 冲突红标，执行写输出并自动建目录；CLI `--merge-dir BASE LEFT RIGHT OUT`

### 文本对比深化（P38，实测 BC 5.2.5 文本菜单）

- **隔离 Isolate（1a）**：右键隔离当前差异块（仅显示该区域），提示条点击显示全部；next/prev 导航限定隔离范围
- **对齐方式 Align With（1b）**：右键启动手动强制行对齐（选一侧行 → 点击另一侧行配对合并为 Replace 行），支持清除对齐
- **缩进调整（1c）**：增加/减少缩进 ±4 空格（仅行首空白，备份 + 编码回写 + 撤销快照 + 重载）
- **编辑导航 Next/Prev Edit（1d）**：已编辑行锚点（左/右行号重映射）+ 循环跳转 + 右上角圆点标记
- **复制文件并打开下一差异（1e）**：右键复制整个文件到另一侧并跳转下一差异（BC Copy File and Open Next Difference）
- **修复**：macOS 双击裸二进制弹出命令行即退出（无参数一律启动 GUI）；主页会话卡片点击不跳转（Frame::show 默认无 click Sense）

### 全视图对标收口（P39，BC 5.2.5 实机扫描 2668 行菜单树 + 12 实机截图）

- **设置对话框（2a，⌘,）**：忽略选项（空白/行尾/大小写/CRLF）+ 编码 + 大小上限集中管理，`apply_settings_env` 写 BCR_ENCODING/BCR_MAX_SIZE；启动时应用
- **新建标签/窗口（2a）**：⌘T 新建当前类型标签（new_tab_like_current）、⌘N 新建窗口（新进程 GUI）、⌥⌘S 会话中心、⌥⌘C 清除会话（重置当前标签）
- **快捷键系统化（2a）**：⌘L 转到行 / ⌘G-⇧⌘G 查找下一上一 / 1-2-3 视图过滤（DiffTab）；快捷键帮助弹窗更新为 BC 式 ⌘ 列表
- **UI 精修（2b）**：等宽字体优先（JetBrains Mono/系统等宽）+ CJK fallback；diff 配色对齐 BC 柔和色调（淡红/淡绿/淡黄）；当前差异行竖条改蓝色 current_bar；工具栏 emoji→矢量符号（⧉ 剪贴板/⚙ 外部工具）；gutter 行号 128/深色底 38
- **会话中心保存当前会话（2c）**：名称输入 + 保存按钮，从 DirTab/DiffTab 提取左右路径写 ~/.bcr-sessions.toml
- **报告生成（2c，⌘P）**：TXT/HTML 格式选择 + 实时预览 + rfd 保存；DirTab 接 report/htmlreport，DiffTab 文本报告（统计 + 差异行摘要）
- **差异部分导航（2c，⇧⌃↓↑）**：按 diff_blocks 区块级跳转（无当前位置→首/末块，有→相邻块），同步 diff_pos 竖条
- **细节三模式（2d）**：文本/16进制（文本文件强制构建字节网格）/对齐方式，View 菜单「细节」子菜单
- **布局（2d）**：边并排/上-下（行高 2x，paint_diff_row_v 垂直堆叠）/网页，View 菜单「布局」子菜单
- **主页卡片精修（2d）**：hover 蓝色描边高亮（1.5px rgb(86,148,240)）+ 圆角 + PointingHand
- **书签（2d）**：⌘⌥⌃0-9 切换书签 / ⌘0-9 跳转（当前顶部行绑定，diff_pos 同步高亮）
- **替换菜单（2e，⇧⌘F）**：Search 菜单「替换…」聚焦替换框（修复 ⌘F 分支抢先）；View 菜单「忽略不重要差异」四忽略开关一键同步；Tools「保存快照」；Session「比较文件使用」子菜单（文本/16进制/图片/表格视图切换 reopen_as_*）

### 工具栏精简（P40，对标 BC 一行 6 组）

- **DiffTab 工具栏 34→~18 控件（1）**：剪贴板→左/右、编辑左/右、忽略空白/行尾/大小写、自动换行、显示空白符、hex 显示选项（地址/值格式）、缩略图等低频控件全部收进菜单（Edit 新增编辑左/右 `start_edit`；View 新增单项忽略/换行/空白/hex 选项）；工具栏保留 BC 式 6 组：打开 | 视图过滤 | 复制→右/左 | 下一/上一差异+计数 | 交换/重载 | 搜索替换
- **DirTab 工具栏精简（2）**：include/exclude glob 输入 + 应用过滤收进左侧过滤面板（「清除全部过滤」同步清空），工具栏保留路径/刷新/交换/内容哈希/仅差异/显示相同/状态过滤/统计/同步/批量
- **其余视图评估**：CsvTab 8 / ImageTab 20（旋转翻转核心）/ MergeTab 15 / FolderMergeTab 2 控件均高频，保留不动

### DirTab 选择操作与过滤扩展（P41，对标 BC 文件夹比较 编辑/视图菜单）

- **展开/折叠全部（1）**：`expand_all`/`collapse_all`（从 entries 收集目录路径折叠、重建树），Edit 菜单 DirTab 分支加两项
- **视图过滤扩展（2）**：ViewFilter 加 `LeftNewer`/`RightNewer`（仅左侧/右侧较新，Differ + mtime 比较 `is_left_newer`/`is_right_newer`），工具栏下拉加 2 项
- **选择操作（3）**：多选集合 `selected_set`（flat 索引）+ 行渲染高亮；`select_all`/`select_none`/`invert_selection`/`select_orphans`（LeftOnly+RightOnly）/`select_newer`（较新项）；Edit 菜单 DirTab 分支加 5 项

### 文本比较编辑补齐与视图辅助（P42，对标 BC 文本比较 编辑/视图菜单）

- **转换文件（1）**：`ConvertMode`+`convert_content` 纯函数（Trim 行尾空白/Tabs→空格/CRLF↔LF）抽到 textedit 供 DiffTab 复用；DiffTab `convert_file` 作用于两侧（.bak 备份+编码回写+撤销快照+重载）；Edit 菜单 DiffTab 分支「转换文件」子菜单
- **剪贴板比较（2）**：DiffTab `⌘V` → load_clipboard_right（BC File>打开剪贴板）；TextEditTab `open_clipboard`（读剪贴板填充内容+撤销快照+未命名另存）；File 菜单 TextEdit 分支转发
- **字符列标尺（3）**：DiffTab `show_ruler` 内容区顶部左右栏 10/20/...200 刻度，View 菜单 checkbox
- **图例/日志/工具栏开关（4）**：View 菜单图例弹窗（差异色/状态徽标含义）、日志面板（最近操作滚动+清空）、工具栏开关（全局 `SHOW_TOOLBAR` AtomicBool 门控 8 个 tab 工具栏渲染）

## [0.3.0] - 2026-08-13

### UI 重构（P33，对标 Beyond Compare 5.2.5 真实界面）

- **标准菜单栏**：新增 BC 式 7 菜单（Session/File/Edit/Search/View/Tools/Help），替代顶部扁平按钮排；语言/主题切换移入 View 菜单；新增快捷键/关于/外部工具说明弹窗（30 个菜单 i18n key × 10 语言）
- **工具栏分组重排**：DiffTab 工具栏按 BC 语义分 6 组（打开/显示选项/编辑/操作/差异导航/搜索替换），组间分隔线
- **文件信息头两行化**：文件名 + 详情行（时间 | 大小 | 编码 | 语法），对标 BC 文件头
- **主页 BC 式改造**：左侧 Sessions 会话列表面板 + 8 类会话大按钮（文本/文件夹/合并/图片/CSV/Hex/文件夹合并/同步）+ 拖放提示语
- **文件夹对比列头**：DirTab 顶部加 BC 式列头（名称/大小/修改时间）
- **状态色对齐 BC 实测**：孤儿（仅一侧）= 紫 rgb(83,44,199)、差异 = 红 rgb(246,39,16)、相同 = 默认黑、未知 = 灰（替换原 L红/R蓝/C黄）

## [0.2.2] - 2026-08-13

### 修复（macOS 安装包）

- **macOS dmg 双击报「bcr 已损坏」**：打包脚本加 ad-hoc codesign（无证书时 `codesign --force --deep --sign -`），避免 Gatekeeper 拦截未签名 .app；本地验证 `Signature=adhoc` + `codesign --verify --deep --strict` 通过

## [0.2.1] - 2026-08-12

### 修复（UI 精修跟进）

- **文本对比左右两页**：两栏固定各占半屏并排（不再被长行撑出视口），顶部加左右文件名头部（固定视口宽度，不随滚动移动）
- **长行不截断**：内容宽度按最长行扩展，超宽时出现水平滚动条，可左右拖动查看完整内容（鼠标拖动/滚动条/触摸板）
- **CI 修复**：恢复 Cargo.lock 至干净状态（windows/windows-core 依赖误降级导致 Windows clippy 编译 wgpu-hal 失败）

## [0.2.0] - 2026-08-12

### UI 差距消除（P32，对标 Beyond Compare 4 全量盘点，A类核心交互 + B类次要差距）

- **差异连接线（A1）**：DiffTab 左右面板间空隙 + 差异行水平连接线（红/绿/黄按差异类型着色），等行弱色分隔；单 ScrollArea 双栏渲染天然同步滚动（A3）
- **直接内联编辑（A2）+ 撤销/重做（A6）**：DiffTab 双击行就地编辑（Enter 提交 / ESC 取消）；编辑/替换入撤销栈（Ctrl+Z / Ctrl+Y 或 Ctrl+Shift+Z，工具栏 ↩/↪ 按钮）
- **右键菜单全覆盖（A4）**：DiffTab/CsvTab/ImageTab/MergeTab 全部行级 context_menu（复制路径/打开所在位置/系统打开/交换左右/忽略差异），DirTab 扩展；`open_with_system_app` 与 `reveal_in_file_manager` 跨平台（macOS open / Windows explorer / Linux xdg-open）提升到 common 复用
- **差异块折叠（A5）**：DiffTab 差异块行首 ▾ 折叠箭头，折叠后隐藏中间行显示「N 行已折叠」占位，点击展开
- **标记忽略差异（B5）**：差异行右键「忽略此行/此块」→ 从导航/统计排除（会话级，右键可取消），弱化显示
- **会话类型起始页（A7）**：欢迎页扩展为网格卡片（文本对比/文件夹对比/三路合并/图片对比/CSV 表格），新增 `open_image_compare` / `open_csv_compare` 独立会话入口，10 语言 i18n
- **快捷键系统化（B1）**：DiffTab F6 下一差异/F7 上一差异（循环跳转，修正索引语义）、F5 重载；DirTab F2 重命名（vfs 跨后端弹窗）+ F5 刷新；全局 Ctrl+W 关闭当前标签；按钮 tooltip 带快捷键提示
- **DirTab 过滤/显示面板（B2）**：左侧可折叠 SidePanel——扩展名（逗号分隔）、大小范围（字节）、修改时间范围（YYYY-MM-DD，自研公历转换）过滤，与工具栏联动，清除/计数显示
- **状态栏信息（B3）**：底部状态栏补当前标签路径（DiffTab 文件名）、行数/行列数（DiffTab 行数、CsvTab 行×列）、选中项数（DirTab 选中 x/y）
- **标签拖拽重排（B6）**：标签栏拖拽换位（`move_tab` 保持 active 指向原标签）
- **独立 Hex 差异导航（B4）**：二进制自动切换 hex 对比视图已有基础上补 F6/F7 差异行循环跳转（滚动定位，`show_rows_offset` 支持初始偏移）
- **工具栏图标细节（B7）**：按钮 tooltip 统一补快捷键提示（如「⟳ 重新加载 (F5)」「下一差异 (F6)」）
- **质量**：每批新增 uikit 测试（egui_kittest 驱动真实标签页交互，含键盘事件），累计 392+ 测试全绿；clippy 0 警告；fmt 干净

### UI 精修（P31，对标 Beyond Compare 视觉）

- **主题引擎**：新增 `src/gui/theme.rs`——集中视觉常量（行高 22、圆角 4、间距统一），差异配色对齐 BC（仅左红/仅右绿/修改黄）按深浅主题微调，启动时对 Dark/Light 两套主题全局应用
- **主窗口**：底部全局状态栏（当前标签统计：Diff 行级 / Dir 目录 / Csv 表格 / Merge 冲突 / Image 帧差异）；标签栏美化（当前标签 strong 高亮 + 关闭按钮 hover 变红）
- **DiffTab**：当前差异行 BC 风格左侧竖条标记（CURRENT_BAR 3px，黄色）
- **DirTab**：目录名文件夹色（浅蓝，深浅主题区分）；文件行状态徽标（圆形底色 + 状态字母，替代纯文本 `[L]`）
- **CsvTab**：表头底色与内容区区分；新增 `stats()` 访问器供状态栏
- **MergeTab**：冲突行左侧黄色竖条标记

### 优化（按差距分析优先级推进）

- **归档内存保护**：tar/7z 全量解压加上限（默认 1 GiB，`BCR_MAX_ARCHIVE_SIZE` 环境变量可调），超限报 `OutOfMemory` 错误而非 OOM 崩溃；`read_tar_with_limit` 支持注入上限（测试用）
- **benchmarks**：新增 `benches/core.rs`（criterion，黑盒 CLI 方式）——文本 diff（1K/10K/50K 行）、文件夹对比（100/1K/5K 文件）、CSV 对齐（1K/10K 行）、同步计划（100/1K 文件）；`cargo bench` 可运行，`cargo bench --bench core -- --test` 验证模式
- **测试稳定性修复**：`dirtab_collapse_hides_children` Windows 偶发失败（默认 `ViewFilter::Diff` 把两侧相同文件滤掉 → flat 为空 → `unwrap()` panic）——测试显式设置 `ViewFilter::All`，消除平台时序依赖
- **基线数据**（本机 arm64）：diff 1K 行 ≈6.8ms / 10K ≈129ms / 50K ≈2.57s；compare 100 文件 ≈57ms

### 文档（P30 收尾）

- **README 新增「安装」章节**：macOS dmg（拖入应用程序/未签名说明）、Windows zip（解压+PATH）、Linux deb/tar.gz（dpkg -i / 解压到 ~/.local/bin），含 SHA256SUMS 校验指引；补充 cargo install（git tag）与 Python 绑定 pip 安装方式
- **README 新增「快速开始」章节**：GUI 与命令行常用用法（diff/compare/sync/merge3/csv/--json），常用选项说明
- **README 已知限制修正**：删除“不处理 No newline 标记”过期条目（P16 已实现 `\ No newline at end of file`，与功能列表矛盾）

### 分发（P30 扩展）

- **应用图标**：新增 `assets/icon.png`（1024px，PIL 生成“双面板差异条”设计）+ `bcr.icns`（iconutil，macOS）+ `bcr.ico`（多尺寸，Windows）
- **macOS 打包**：Info.plist 加 CFBundleIconFile，icns 拷入 Resources
- **Linux 打包**：deb 含 256px 图标（/usr/share/icons/hicolor）+ bcr.desktop 桌面入口（Exec=bcr gui）
- **Windows 打包**：zip 内含 bcr.ico

## [0.1.0] - 2026-08-11

首个里程碑版本：完整对标 Beyond Compare 核心场景的对比/合并/同步工具。

### 里程碑 M1-M6（核心）

- **M1 文本 diff**：unified 输出 + 行内高亮（Myers/Patience 双算法）+ 忽略空白/行尾/大小写 + git 兼容退出码
- **M2 文件夹对比**：walkdir 递归 + blake3 深度模式 + glob 过滤 + 状态输出
- **M3 三路合并**：diff3 归并 + git 风格冲突标记 + git mergetool 兼容
- **M4 同步引擎**：update/mirror/two-way 三模式 + dry-run 预览 + mtime 保留
- **M5 GUI**：egui 桌面应用（并排 Diff/目录树/三路合并多标签）+ 虚拟化渲染 + 搜索/跳转 + 主题/设置持久化 + Git 集成
- **M6 虚拟文件系统**：Vfs trait 统一抽象 + 跨后端混合对比

### P0-P7（增强）

- **P0** 编码检测与二进制检测（GBK/UTF-16/UTF-32/BOM + 二进制识别）
- **P1** 语法高亮（syntect）+ 二进制 hex 对比（CLI `bcr hex` + GUI 自动切换）
- **P2** 重命名/移动检测（内容哈希匹配 `[M]` 标记）
- **P3** 分块流式读取（大文件内存 O(64KB)）
- **P4** HTML 对比报告 + 会话保存/恢复（session save/list/run/delete）
- **P5** 同步增强：mirror/update 移动检测 `[MOVE]` + mirror 空目录清理 `[RMDIR]`
- **P6** 三路文件夹对比（compare3，10 状态标记）
- **P7** CSV/表格对比（主键/行号对齐、列级 diff、引号字段解析）

### P8-P16（GUI/工作流完善）

- **P8** 图片对比（imgcmp 逐像素 diff + GUI ImageTab 并排/叠加/缩放；GIF/WebP 多帧导航 + 缩略图条 + fit-to-window + 🎯 差异区域定位）
- **P9** GUI 同步操作面板（build_plan/execute_op 纯逻辑接口 + 同步向导 + 单项操作）
- **P10** 比较规则 Profile（save/list/delete + `--profile` 合并 + GUI 规则面板）
- **P11** 报告格式（--txt/--csv）+ 字段定制（--report-fields）
- **P12** 文件属性与符号链接（--compare-attrs）
- **P13** hex 编辑（GUI 二进制视图双击行编辑）
- **P14** 细节打磨（自动刷新 2s / 手动对齐 / 批量复制/删除）
- **P15** 文本 diff 细节（`\ No newline at end of file` + --ignore-crlf）
- **P16** 会话收藏（★ + 最近使用排序）

### P17-P23（性能/远程/报告深度）

- **P17** 比较结果缓存（size+mtime 快照，LRU 64 条，命中秒开）
- **P18** 报告布局模板（--report-title / --report-no-stats）
- **P19** Profile export/import（迁移/分享）
- **P20** 目录对比右键菜单（复制路径/系统应用打开）
- **P21** 内容过滤规则（--ignore-lines 正则忽略差异行）
- **P22** 报告深度定制（--report-sort / --report-group 状态分组）
- **P23** GUI 拖放排序

### P24-P27（特殊格式 / 版本比较 / 云盘浏览 / 自动化）

- **P24** MP3 标签比较器（自研 ID3v1/v2 解析，UTF-8/UTF-16/ISO-8859-1，`bcr mp3tag` 字段级差异）
- **P25** 版本比较模式（--compare-version，从 FileVersion/ProductVersion 提取，UTF-16/ASCII，段数值比较）
- **P26** GUI 云盘浏览（☁ 窗口输入 webdav/s3/onedrive/dropbox/sftp/ftp URL，扫描并打开目录对比）
- **P27** 自动化：全命令 `--json` 契约（compare.v1/sync.v1/compare3.v1/csv.v1/merge.v1/mp3tag.v1/imgcmp.v1）+ Python 绑定 `bindings/bcr.py`（纯标准库 dataclass API）+ 纯数据任务清单 `bcr task run/check`（JSON/TOML，%date%/%time%/%fn_time%/%env:VAR%/%1-%9 动态变量，差异不中止语义）

### P29（CSV 表格 GUI）

- **CsvTab 标签页**：并排渲染左右表格，行按主键/行号对齐，行级状态着色 + 单元格级差异高亮（左红右黄）
- **工具栏**：主键下拉、分隔符（`,`/`\t`）、显示相同、状态过滤（全部/仅差异/仅左/仅右/仅修改/仅相同）
- **表头点击排序**（升/降，纯显示排序）+ 统计栏
- **入口路由**：目录双击/手动对齐/打开对比/拖放/CLI 启动自动识别 .csv/.tsv/.tab 进表格视图
- **结构化 API**：`csvcmp::align_tables` 返回逐行状态 + 变化列（RowStatus/AlignedRow）；CLI 文本输出契约 csv.v1 不变
- i18n：10 语言新增 CsvTitle/CsvKeyCol/CsvDelimiter/CsvRowAlign/CsvFilter* 条目

### P28（全面对标收口，A/B/C 差距消除）

- **A1** 三路文件夹合并 `merge3`（BASE/L/R → 输出目录，文本自动三路合并 + 冲突标记，--dry-run/--json）
- **A2** 保存自动备份（GUI 编辑保存前生成 .bak）
- **A3** 剪贴板对比（GUI 剪贴板→左/右，arboard 跨平台）
- **A4** 文本替换（GUI 查找升级为替换/全部替换，按原编码回写）
- **A5** 通用音频标签（mp3tag 魔数自动识别 MP3/FLAC/OGG/MP4/AAC，Vorbis comment + MP4 ilst 自研解析）
- **A6** FTPS 后端（ftps:// implicit TLS，端口默认 990）
- **A7** 忽略文件夹结构（compare/sync --ignore-structure 按文件名跨目录对齐）
- **A8** 自动换行（GUI word wrap，BC5 特性）
- **A9** 转换后比较（diff --convert 统一换行符）
- **A10** 打印报告（compare --print，lp/lpr/PowerShell Out-Printer）
- **A11** 缩略图总览（GUI 文本对比右侧迷你差异地图，点击跳转）
- **A12** CAB/ISO 归档后端（cab:// 纯 Rust + iso:// 外部 7z/bsdtar）
- **A13** SVN 后端（svn:// 外部 svn 命令，只读）
- **A14** 第三方对比工具（~/.bcr-external.toml 扩展名映射，diff --external）
- **B1** 目录状态过滤（GUI 下拉：全部/差异/仅左/仅右/仅移动/仅相同）
- **B2** 后台多任务（GUI 对比/同步后台线程 + 进度条 + 暂停/继续/取消）
- **B3** HTML 报告深度（--report-template 模板 + --report-link-files 文件级链接）
- **B4** 符号链接跟随（compare/sync --follow-symlinks）
- **C1** 大文件内存优化（memmap2 只读映射，默认上限 64MB→256MB）
- **C2** 7z 可写（sevenz-rust2 LZMA2 全量重写 + 原子替换）
- **C3** SFTP host key 校验（TOFU 保存 ~/.bcr-known-hosts，sftp+insecure:// 兼容跳过）
- **C4** FTP mtime（MFMT 扩展设置，不支持时静默降级）

### 后端扩展（M6b-M6h）

- **M6b** tar/tar.gz/tar.bz2/tar.xz/7z 只读后端（`tar://` / `7z://`）
- **M6c** ZIP 后端可写（write/delete/set_mtime/rename 全量重写+原子替换）
- **M6d** FTP 后端（可读写，匿名登录/被动模式）
- **M6e** tar 可写（tar/tar.gz/tar.xz 全量重写）
- **M6f** WebDAV 后端（PROPFIND/GET/PUT/DELETE/MKCOL/MOVE，Basic Auth）
- **M6g** Amazon S3 后端（`s3://`，rust-s3，MinIO endpoint）
- **M6h** OneDrive（Graph API）+ Dropbox（Dropbox API）云存储后端

### 工程/质量

- **I18N**：10 语言支持（zh/en/de/ja/ko/es/pt/ar/ru/fr），翻译表宏保证穷尽
- **CI**：GitHub Actions 三端矩阵（ubuntu/windows/macos）fmt/clippy 门禁 + 验收测试 + 跨平台专项
- **验收套件**：142 用例（tests/acceptance.sh + cross_platform.sh）
- **单元测试**：275 用例

### 文档

- README：完整功能矩阵 + 使用示例 + 云凭证配置说明
- docs/P0-P1-design.md：编码检测/语法高亮设计稿
- docs/P27-python-binding-design.md：自动化方案 v3 设计稿
- docs/automation.md：自动化指南（JSON 契约参考 + bcr.py API + 任务清单 + 场景示例）

[0.4.0]: https://github.com/kevienkay/bcr/releases/tag/v0.4.0
[0.1.0]: https://github.com/kevienkay/bcr/releases/tag/v0.1.0
[0.2.2]: https://github.com/kevienkay/bcr/releases/tag/v0.2.2
[0.2.1]: https://github.com/kevienkay/bcr/releases/tag/v0.2.1
[0.2.0]: https://github.com/kevienkay/bcr/releases/tag/v0.2.0

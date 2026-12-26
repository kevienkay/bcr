# 开发与架构

环境和源码安装见 [README](../README.md#环境配置)。阶段记录见 [开发历程](history.md)，近期迁移与验证见 [P69](P69-gpui-migration.md)。

## 架构

```
src/bin/        duetdiff 主命令及 bcr 兼容命令
src/lib.rs      共享 CLI 入口（clap 子命令分发，全局 --lang/--encoding/--max-size）
src/diff.rs     M1 参数解析、输入读取、diff 引擎（similar::capture_diff_slices）
src/render.rs   M1 unified 渲染：hunk 分组、行内高亮、ANSI 着色
src/encoding.rs P0 编码检测与二进制检测：decode 检测链、TextFile、按原编码回写
src/highlight.rs P1 语法高亮：syntect 主题/语法识别/行高亮
src/compare.rs  M2 目录扫描（walkdir）、双模式比较、glob 过滤、状态输出
src/compare3.rs P6 三路文件夹对比：BASE/LEFT/RIGHT、10 状态标记
src/csvcmp.rs   P7 CSV/表格对比：主键对齐、列级 diff、引号字段解析
src/merge.rs    M3 三路合并：diff3 归并（collect_block + apply_regions）、冲突标记
src/fsscan.rs   共享扫描/过滤/哈希模块（本地实现，compare 与 sync 共用）
src/sync.rs     M4 同步引擎：三模式计划生成、dry-run、mtime 保留复制、移动检测、空目录清理
src/sideview.rs M5 并排 diff 数据模型：行级 ops 展开为并排行（行号+行内高亮），纯逻辑可单测
src/mergeview.rs M5 三路合并视图模型：块级对齐 + 冲突标记 + 解决选择
src/hexview.rs  P1 hex 对比数据模型：行构建/渲染（分块，支持超大文件）
src/htmlreport.rs P4 HTML 报告渲染
src/session.rs  P4 会话持久化（~/.bcr-sessions.toml）
src/desktop/     默认 GPUI 窗口、会话、编辑器、差异对齐与列表
src/gui/         旧版 egui 窗口：mod.rs（多标签/主题/持久化）、difftab（并排+搜索+跳转+hex）、
                 dirtab（目录导航）、mergetab（三路合并）、common（虚拟化渲染/着色）
src/vfs/        M6 虚拟文件系统：mod.rs（Vfs trait + LocalVfs + 路径解析）、zip.rs（ZIP 读写）、
                archive.rs（tar/压缩变体/7z，tar.bz2 只读）、sftp.rs（russh 纯 Rust SFTP）
src/i18n.rs     I18N：Lang 枚举 + Key 枚举 + 全局语言 + t()/fmt()
src/i18n_tables.rs I18N 翻译表（10 语言 × 全量 Key，宏保证穷尽）
```

关键设计：

- **比较键与输出分离**：忽略选项作用于归一化后的"比较键"，输出始终保留原始行，不会因忽略空白而丢内容
- **两级 diff**：行级 diff 定位变更行，变更行对再跑字符级 diff 得到行内高亮区间
- **hunk 分组**：仅按变更 op 之间的间隔决定是否断开（间隔 > 2×3 行上下文则新开 hunk）
- **编码/二进制统一入口**：所有文本入口共用 `encoding::decode` 检测链，CLI 与 GUI 行为一致，编辑保存按原编码回写

## 本地检查

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
bash tests/acceptance.sh
bash tests/cross_platform.sh
```

## 兼容界面与原型

默认桌面位于 `src/desktop`。旧 egui 界面保留为可选构建：

```bash
cargo run --locked --features legacy-egui -- gui
cargo test --locked --features legacy-egui
```

GPUI 独立原型、基准复跑方法与测量口径见 [原型说明](../prototypes/gpui/README.md) 和 [验证记录](P67-gpui-validation.md)。

## 打包与分发

桌面图标位于 [assets/duetdiff](../assets/duetdiff/)。`duetdiff.png` 是原稿，`duetdiff-256.png` 用于主页和 Linux 桌面，`duetdiff.icns` 用于 macOS，`duetdiff.ico` 用于 Windows。

打包设计见 [P30](P30-packaging.md)，实际脚本为 [macOS](../scripts/package-macos.sh)、[Windows](../scripts/package-windows.ps1) 和 [Linux](../scripts/package-linux.sh)。CI 与发布配置分别位于 [.github/workflows/ci.yml](../.github/workflows/ci.yml) 和 [.github/workflows/release.yml](../.github/workflows/release.yml)。

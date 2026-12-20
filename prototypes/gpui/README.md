# bcr GPUI 验证程序

独立验证 GPUI 0.3.0 + GPUI Kit 1.0.0 对双栏文本比较的适用性。正式 bcr 仍使用 egui，本目录有独立 Cargo.lock 和 Rust 1.100.1 工具链配置。

## 运行

先在仓库根目录构建现有比较引擎：

```bash
cargo build --release --locked
cd prototypes/gpui
cargo run --release --locked -- --lines 10000
```

macOS 可创建本目录下的临时 app bundle 并启动：

```bash
bash run-macos.sh --lines 10000
```

打开实际 UTF-8 文件：

```bash
cargo run --release --locked -- /absolute/left.rs /absolute/right.rs
```

通过 `BCR_BIN=/absolute/path/to/bcr` 指定引擎。默认使用仓库 `target/release/bcr`。

验证内容包括：双栏全文显示、按增删行填充占位、同步滚动、差异导航、可选自动换行、深浅主题、选择复制、编辑、撤销重做、搜索和原生编辑菜单。输入文件不会被覆盖。编辑后点击「重新比较」重建对齐，保留编辑器撤销历史；此原型尚未实现增量实时 diff。

`--highlight` 启用 Rust 语法高亮。默认关闭高亮，以便分开测量两种场景。

## 性能验证

```bash
bash benchmark.sh
```

自动在真实窗口中运行：1 万行和 10 万行分别 3 次，另加 10 万行语法高亮场景。每次先预热 30 帧，再测试 180 帧连续滚动、12 帧强制访问最长行、48 帧跨区域跳转。两侧最长行分别约 9.6KB / 14.4KB。输出保存在被 git 忽略的 `results/`，不与正式构建依赖混用。

单独测量：

```bash
cargo run --release --locked -- --lines 100000 --benchmark --exit-after-benchmark --output /tmp/bcr-gpui-100k.json
```

字段口径：

- `engine_subprocess_ms`：现有 bcr CLI 的进程启动、diff 和 JSON 输出总耗时。
- `adapter_ms`：JSON 行区间转换为双栏对齐模型的耗时。
- `editor_install_ms`：将原文、行背景和占位提供器安装进编辑器状态的同步耗时，不含首次完整绘制。
- `load_to_install_ms`：从后台任务开始到编辑器状态安装结束；不能作为首个可交互帧耗时。
- `draw_cpu_*`：GPUI 内建 profiler 的 `Window::draw` CPU 耗时，扣除预热数据；不代表 GPU 完成耗时。
- `draw_cpu_max_ms`：采样中最长的 CPU 绘制帧，补充 p95 未体现的偶发长帧。
- `present_interval_p95_ms`：GPUI 记录的连续呈现帧间隔。
- `dirty_to_present_p95_ms`：框架记录的失效到呈现时间；不是物理键盘输入到屏幕出光延迟。
- `max_sync_error_px`：采样帧起点，左右编辑器视口偏移的最大差值。
- `max_visible_rows_per_editor`：采样时每个编辑器最大的可见行数，用于确认虚拟化确实生效。
- `rss_kib`：采样结束时 `ps` 报告的进程 RSS，非峰值、非独占内存，也不包含 bcr 子进程。

滚动/跳转采样使用编辑器视口 API 驱动。实际滚轮事件派发另有交互测试。固定宽高、数据、构建模式与显示器刷新率比较结果，避免编译时并行测量。

## 正确性和交互测试

```bash
cargo test --release --locked
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
```

测试覆盖真实 bcr JSON 契约、对齐行坐标、占位不进入剪贴板、原生滚轮事件、视口虚拟化、程序跳转、差异按钮、长行换行对齐、Unicode 组合态协议和撤销重做，以及重新比较后保留撤销历史。

输入法测试驱动编辑器的 UTF-16 preedit/commit 协议；不能代替系统拼音输入法候选窗实测。macOS 原生窗口的 Unicode 粘贴及撤销重做另行操作验证。

## 实现边界

- `engine.rs` 调用 bcr 的 `diff --json`，验证器不另写 diff 算法。
- `surface.rs` 使用 `SpacerProvider` 投影空行，不在原文中插入换行；行号、选择和复制保持原文语义。
- `probe.rs` 协调两个 Editor。滚动同步用即时位移接口，延后布局的程序跳转在下一帧复核；换行或宽度变化后重新计算占位。
- `bench.rs` 采样真实窗口的 CPU 绘制及呈现数据。
- 尚未验证 Windows/Linux、真实系统输入法候选窗、不同显卡与物理高 DPI 屏幕。
- 本轮不覆盖三路合并、文件夹树、CSV、HEX 和图片视图，也不宣称 GPUI 已能直接替代全部现有 GUI。
- 单侧内建搜索条会改变该侧正文起点。正式页面需统一搜索区域；本原型保留该适配缺口，详见验证报告。

评估结论与测量结果见仓库的 `docs/P67-gpui-validation.md`。

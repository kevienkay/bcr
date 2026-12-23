# bcr

Beyond Compare 风格的文件比较工具，提供图形界面和命令行，支持文本、文件夹、表格、图片、二进制比较，以及三路合并和目录同步。

## 环境配置

使用安装包无需安装 Rust；只有从源码构建时才需要以下开发环境。图形界面需要可用的桌面会话和图形驱动。

### 从源码构建的依赖

先安装 Git 和 rustup。仓库的 `rust-toolchain.toml` 固定使用 Rust **1.100.1**，进入仓库后由 rustup 自动选择工具链。

| 平台 | 构建依赖 |
| --- | --- |
| macOS | Xcode Command Line Tools，可执行 `xcode-select --install` 安装 |
| Windows | Visual Studio Build Tools 的“使用 C++ 的桌面开发”工作负载、MSVC Rust 工具链，以及已加入 PATH 的 CMake、NASM |
| Linux | C/C++ 编译器、pkg-config、CMake，以及下列 GUI 开发库；GUI 使用 X11 和 Vulkan |

Debian/Ubuntu 构建依赖：

```bash
sudo apt-get update
sudo apt-get install -y \
  build-essential pkg-config cmake \
  libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libgtk-3-dev libgl1-mesa-dev libwayland-dev libfontconfig-dev \
  libvulkan1 mesa-vulkan-drivers
```

Python 绑定需要 Python **3.9+** 和可执行的 `bcr`。使用 ISO 后端需额外安装 `7z` 或 `bsdtar`，使用 SVN 后端需安装 `svn`。

## 安装

### 安装包

从 [Releases](https://github.com/kevienkay/bcr/releases) 选择对应平台和架构的安装包。以下文件名中的 `VERSION` 需替换为下载的版本号。

**macOS**：打开 `.dmg`，将 `bcr.app` 拖入“应用程序”，然后启动。命令行入口为：

```bash
/Applications/bcr.app/Contents/MacOS/bcr --help
```

**Windows**：运行 `.msi`，按向导完成安装；也可解压便携版 `.zip`，双击 `bcr.exe`。MSI 安装后可从开始菜单启动，并在终端运行 `bcr --help`。

**Linux**：按发行版选择安装方式。

```bash
# Debian / Ubuntu
sudo apt install ./bcr-VERSION-linux-x86_64.deb

# Fedora / RHEL
sudo dnf install ./bcr-VERSION-linux-x86_64.rpm

# AppImage
chmod +x bcr-VERSION-linux-x86_64.AppImage
./bcr-VERSION-linux-x86_64.AppImage gui

# tar.gz 便携版
mkdir -p ~/.local/bin
tar xzf bcr-VERSION-linux-x86_64.tar.gz -C ~/.local/bin
```

使用便携版时，将可执行文件所在目录加入 PATH。安装后可执行 `bcr --version` 检查。

### 从源码安装

完成上述环境配置后：

```bash
git clone https://github.com/kevienkay/bcr.git
cd bcr
cargo install --path . --locked
bcr --version
```

Cargo 将可执行文件安装到 `~/.cargo/bin`，请确保该目录已加入 PATH。也可只在仓库内构建运行：

```bash
cargo build --release --locked
./target/release/bcr gui
```

Windows 下对应文件为 `target\release\bcr.exe`。

### Python 绑定（可选）

在仓库根目录安装：

```bash
python -m pip install ./bindings
```

绑定通过子进程调用 `bcr`，可将其加入 PATH，或通过 `BCR_BIN` 指定可执行文件路径。详细用法见 [自动化指南](docs/automation.md)。

## 功能

| 功能 | 支持内容 |
| --- | --- |
| 文本比较与编辑 | 行级和字符级高亮、同步滚动、自动换行、查找替换、忽略规则、左右复制、撤销/重做、原编码保存 |
| 文件夹比较 | 元数据和内容比较、移动检测、文件名配对、目录快照和按文本规则比较 |
| 比较与合并 | 两路或三路文本合并、逐块或逐行解决冲突、两路或三路文件夹合并 |
| 目录同步 | 单向更新、镜像、双向同步、预览和逐项修改动作 |
| 表格 | CSV/TSV 编辑、主键和列对齐、Excel/HTML 导入、数字与日期容差 |
| 十六进制比较 | 字节差异、偏移跳转、字节序显示、编辑与双向复制 |
| 图片比较 | PNG/JPEG/GIF/WebP/BMP、多帧、差异叠加、旋转翻转、容差与偏移调整 |
| 媒体比较 | 媒体元数据、音频标签比较，以及 GUI 中的 WAV 波形 |
| 远程与归档 | 本地、ZIP、tar、7z、CAB、ISO、SFTP、FTP/FTPS、WebDAV、S3、OneDrive、Dropbox、SVN；读写能力因后端而异 |
| 会话与报告 | 多标签、多窗口、保存会话与工作空间；HTML、文本和 CSV 报告 |
| 脚本自动化 | JSON 输出、Python API、JSON/TOML 任务清单；CLI 支持保存和复用比较规则 |

支持自动检测常见文本编码，也可手动指定。CLI 提供十种语言；GUI 可切换主题和语言，部分高级操作文案仍为中文。各后端及界面的具体范围见 [使用限制](docs/limitations.md)。

## 使用方法

### 图形界面

```bash
bcr gui                              # 打开主页
bcr gui old.txt new.txt               # 文本比较
bcr gui old-dir new-dir               # 文件夹比较
bcr gui --merge left.txt right.txt
bcr gui --merge base.txt left.txt right.txt
bcr gui --merge-dir base-dir left-dir right-dir output-dir
bcr gui --merge-dir left-dir right-dir output-dir
bcr gui --edit notes.txt              # 单文件编辑
bcr gui --patch changes.patch         # 查看补丁
bcr gui --workspace workspace.toml    # 打开工作空间
```

在主页选择会话类型，或拖入两个文件/文件夹开始比较。文件夹页双击文件对可打开新标签；文本页选择差异后可复制到另一侧。工具栏“更多”提供高级操作，窗口菜单提供标签移动与窗口合并。详见 [图形界面操作指南](docs/P68-gpui-desktop.md)。

### 命令行

```bash
# 文本比较：忽略空白、显示语法高亮
bcr diff old.rs new.rs --ignore-whitespace --highlight

# 文件夹内容比较，排除构建目录并输出统计
bcr compare old-dir new-dir --compare-content --exclude 'target/**' --summary

# 三路合并文本，结果写入文件
bcr merge base.txt left.txt right.txt -o merged.txt

# 目录同步：先预览，再执行
bcr sync source-dir backup-dir --mode update --dry-run
bcr sync source-dir backup-dir --mode update

# 表格、二进制、图片比较
bcr csv old.csv new.csv --key id
bcr hex old.bin new.bin
bcr imgcmp old.png new.png

# 导出报告或 JSON 结果
bcr compare old-dir new-dir --html report.html
bcr compare old-dir new-dir --json

# 保存目录元数据并与后续状态比较
bcr snapshot old-dir -o before.bcr-snapshot.json
bcr compare before.bcr-snapshot.json new-dir
```

同步模式中，`update` 复制新增和更新文件，`mirror` 还会删除目标侧独有文件，`two-way` 双向同步。先用 `--dry-run` 检查计划；双向同步需检查内容时加 `--compare-content`。

比较命令通常以 `0` 表示无差异、`1` 表示有差异或冲突、`2` 表示错误；同步的 `--dry-run` 返回 `1` 表示存在待执行操作。完整参数可通过 `bcr --help` 和 `bcr <子命令> --help` 查看。

### 常用配置与会话

| 配置 | 参数 / 环境变量 |
| --- | --- |
| 语言 | `--lang en` / `BCR_LANG=en`，语言代码：`zh/en/de/ja/ko/es/pt/ar/ru/fr` |
| 文本编码 | `--encoding gbk` / `BCR_ENCODING=gbk`，未指定时自动检测 |
| 文本文件大小上限（MB） | `--max-size 128` / `BCR_MAX_SIZE=128` |
| Python 调用的二进制 | `BCR_BIN=/path/to/bcr` |

```bash
bcr --lang en diff old.txt new.txt
bcr --encoding gbk diff old.txt new.txt
bcr session save backup source-dir backup-dir --compare-content
bcr session list
bcr session run backup
```

GUI 的主题、语言等设置保存在 `~/.bcr-gui.toml`，会话保存在 `~/.bcr-sessions.toml`；Windows 下位于用户目录。

更多示例：[命令行指南](docs/usage.md) · [Git 集成](docs/usage.md#git-集成) · [远程与归档配置](docs/usage.md#远程与归档) · [自动化指南](docs/automation.md)。其他项目文档见 [文档目录](docs/README.md)。

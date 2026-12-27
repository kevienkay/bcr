# DuetDiff 命令行使用指南

安装和常用操作见 [README](../README.md)。本页保留较完整的命令示例；JSON、Python API 和任务清单见 [自动化指南](automation.md)。

以下示例假定 `duetdiff` 已加入 PATH。带空格的路径需加引号；比较命令返回 `1` 表示发现差异，不一定是执行错误。`sync` 不带 `--dry-run` 会执行操作。

## 常用命令示例

```bash
# 多语言：--lang 或 BCR_LANG（zh/en/de/ja/ko/es/pt/ar/ru/fr）
duetdiff --lang en diff old.rs new.rs
BCR_LANG=de duetdiff compare src/ backup/ --summary
duetdiff gui --lang ja old.rs new.rs

# 编码：--encoding 或 BCR_ENCODING（utf-8/utf-16le/gbk/big5/shift_jis 等，默认自动检测）
duetdiff --encoding gbk diff 中文旧文件.txt 中文新文件.txt
BCR_ENCODING=utf-16le duetdiff diff a.txt b.txt

# 显式指定文本文件大小上限（MB）
duetdiff --max-size 128 diff big1.log big2.log

# GUI 并排 Diff 视图（语法高亮 + 行内编辑）
duetdiff gui old.rs new.rs
duetdiff gui --ignore-whitespace old.rs new.rs

# 预览同步计划（不执行）
duetdiff sync src/ backup/ --mode mirror --dry-run

# 单向更新（左→右）
duetdiff sync src/ backup/ --mode update

# 双向同步，内容级冲突检测
duetdiff sync laptop/ nas/ --mode two-way --compare-content --summary

# 三路合并（无冲突自动合并）
duetdiff merge base.py left.py right.py -o merged.py

# 冲突时输出标记块，退出码 1
# <<<<<<< LEFT / ======= / >>>>>>> RIGHT

# 作为 git mergetool 使用（需先配置，下文有示例）
git mergetool --tool=duetdiff

# 目录对比（快速模式）
duetdiff compare old-dir new-dir

# 深度内容对比 + 统计
duetdiff compare old-dir new-dir --compare-content --summary

# 排除 build 目录和日志，只看源码差异
duetdiff compare src/ src-copy/ --exclude 'target/**' --exclude '*.log'

# 基本文本对比
duetdiff diff old.rs new.rs

# 忽略空白 + 强制颜色
duetdiff diff --ignore-whitespace --color=always old.rs new.rs

# 语法高亮
duetdiff diff --highlight old.rs new.rs

# stdin 对比
printf 'a\nb\n' | duetdiff diff - new.txt -L stdin -L file

# 十六进制对比（二进制文件，P1）
duetdiff hex old.bin new.bin
duetdiff hex old.bin new.bin --show-same

# 目录对比 + 移动/重命名检测
duetdiff compare old-dir new-dir
duetdiff compare old-dir new-dir --detect-moves false

# 三路文件夹对比
duetdiff compare3 base/ left/ right/
duetdiff compare3 base/ left/ right/ --compare-content --summary

# CSV/表格对比
duetdiff csv a.csv b.csv
duetdiff csv a.csv b.csv --key id --summary
duetdiff csv a.tsv b.tsv --delimiter '\t' --no-header

# 导出 HTML 对比报告
duetdiff compare old-dir new-dir --html report.html

# 会话保存/复跑/删除
duetdiff session save backup old-dir new-dir --compare-content --exclude 'target/**'
duetdiff session list
duetdiff session run backup
duetdiff session delete backup

# 作为 git difftool 使用
git difftool --tool=duetdiff
```

## 远程与归档

`compare` 和 `sync` 的目录参数可以混用本地目录与虚拟后端：

| 路径形式 | 内容 |
| --- | --- |
| `zip://backup.zip` | ZIP 归档 |
| `tar://backup.tar.gz`、`7z://backup.7z` | tar 及压缩变体、7z |
| `cab://files.cab`、`iso://disc.iso` | CAB、ISO，只读 |
| `sftp://user@host/path` | SFTP 目录 |
| `ftp://host/path`、`ftps://host/path` | FTP、隐式 TLS 的 FTPS |
| `webdav://host/path`、`webdavs://host/path` | WebDAV 目录 |
| `s3://bucket/prefix` | S3 对象存储 |
| `onedrive://path`、`dropbox://path` | 云盘目录 |
| `svn://host/path` | SVN 仓库，只读 |

```bash
duetdiff compare src/ 'zip://backup.zip' --compare-content
duetdiff compare local/ 's3://my-bucket/backups' --compare-content
duetdiff sync local/ 'sftp://alice@nas/srv' --mode update --dry-run
```

S3 使用 `AWS_ACCESS_KEY_ID`、`AWS_SECRET_ACCESS_KEY` 和 `AWS_REGION`；兼容 S3 的服务可用 `AWS_ENDPOINT` 指定端点。OneDrive/Dropbox 使用 `BCR_ONEDRIVE_TOKEN` / `BCR_DROPBOX_TOKEN`，或在用户目录的 `.bcr-cloud.toml` 中配置：

```toml
[onedrive]
token = "YOUR_ONEDRIVE_ACCESS_TOKEN"

[dropbox]
token = "YOUR_DROPBOX_ACCESS_TOKEN"
```

在默认桌面版的“远程…”可直接发起 OneDrive 或 Dropbox 登录。启动前设置 `BCR_ONEDRIVE_CLIENT_ID` 或 `BCR_DROPBOX_CLIENT_ID`，并在相应的公开客户端应用中登记回调 `http://127.0.0.1:53682/bcr-oauth`。OneDrive 使用委托权限 `Files.ReadWrite`，Dropbox 使用 `files.metadata.read`、`files.content.read` 和 `files.content.write`。应用注册及与账号授权有关的配置见 [Microsoft 文档](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow) 和 [Dropbox 文档](https://docs.dropboxapi.com/dropbox-api/docs/oauth)。

桌面版默认只在进程内保留浏览器授权。勾选“登录时保存到系统凭据库”会申请离线授权，将刷新令牌按服务商及客户端 ID 保存。重启后在“已存登录”中选择“恢复登录”。“清除本机登录”会删除本机保存的凭据，云盘端撤销授权需在服务商账户中完成。浏览器登录过期且不能续期时，操作会报错，以免静默切换到环境变量里的其他账号。

ISO 需要外部 `7z` 或 `bsdtar`，SVN 需要 `svn`。tar.bz2、CAB、ISO、SVN 只读；归档的内存占用、mtime 和主机校验行为见 [使用限制](limitations.md)。

## 目录快照与报告

```bash
duetdiff snapshot backup/ -o before.bcr-snapshot.json
duetdiff compare before.bcr-snapshot.json backup/ --compare-attrs
duetdiff compare old/ new/ --html report.html --report-link-files --report-detail-files 0 --report-detail-kib 512
```

快照保存文件名、大小、修改时间和可用的文件属性，可作为文件夹比较的一侧。使用其他文件名时，在比较路径前加 `snapshot://`。报告的 `--report-detail-files 0` 会尝试为全部差异文件添加文本详情。

## Git 集成

将以下内容加入 Git 配置后，可使用 `git difftool --tool=duetdiff` 和 `git mergetool --tool=duetdiff`：

```ini
[difftool "duetdiff"]
    cmd = duetdiff diff "$LOCAL" "$REMOTE" -L "$LOCAL" -L "$REMOTE"

[mergetool "duetdiff"]
    cmd = duetdiff merge "$BASE" "$LOCAL" "$REMOTE" -o "$MERGED"
    trustExitCode = false
```

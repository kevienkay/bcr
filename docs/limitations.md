# 使用限制

本页从原 README 的已知限制迁入并按当前源码整理。基本使用见 [README](../README.md)。

## 文件、比较与同步

- 文本 diff 整文件读入内存，超过 `--max-size` 上限（默认 256MB）报错；超大文件内容比较走流式哈希
- 二进制文件已做检测：CLI diff/merge 报错 exit 2；GUI 自动切 hex 视图
- GPUI 目录对比的 glob 过滤在 GUI 中以逗号分隔输入；拖放仅支持本地文件
- tar.bz2 后端只读（无纯 Rust 编码器）；tar/7z 全量解压进内存，超大归档建议 zip 或本地；FTP 无标准 mtime 设置命令（已用 MFMT 扩展，服务器不支持时静默降级，同步建议 `--compare-content`）；SVN/ISO 走外部命令（7z/bsdtar/svn），未安装时友好报错
- FTP 支持在同一任务中重新连接并恢复中断的传输。下载续传依赖服务器提供文件大小、修改时间及 REST。上传续传使用临时远程文件，依赖服务器支持 REST 和临时文件写入。
- 快速模式依赖 mtime，跨文件系统/拷贝场景建议用 `--compare-content` 保证准确（与 BC 行为一致）
- 三路合并输入的 stdin 不能同时用（`-` 只能出现一次）
- 与 git 的行为差异：两侧对**相邻行**的独立修改，bcr 按经典 diff3 语义无冲突合并，git 保守判冲突
- sync 快速模式下无法检测“mtime 相同但内容不同”，two-way 冲突检测需 `--compare-content`
- 语法高亮仅在 GUI 与 `diff --highlight` 生效；CLI compare/sync 输出无语法色
- SFTP host key 校验默认 TOFU（首次连接保存到 `~/.bcr-known-hosts`）

## 图形界面范围

当前默认使用 GPUI。部分高级文案仍为中文。Windows 资源管理器集成使用经典右键菜单。云盘浏览器授权需要注册应用的客户端 ID，默认仅本次运行有效。选择保存登录时，刷新令牌写入系统凭据库，需要可用的钥匙串、Windows 凭据管理器或 Linux Secret Service。远程编辑保存会校验写入前后的内容，不能排除检查与写入之间的并发变更。具体操作见 [桌面版操作指南](P68-gpui-desktop.md)。旧界面可按 [开发指南](development.md#兼容界面与原型) 启用。

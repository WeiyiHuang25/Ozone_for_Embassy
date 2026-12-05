面向 SEGGER Ozone 3.40j 的 Embassy 任务调试插件。首版解析器支持小端 Cortex-M 上的 embassy-executor 0.10.0。可以查看已启动任务、嵌套等待、select / join 分支和 Signal 地址，并从 Embassy Tasks 小窗双击跳转到 Ozone 源码行。

- Windows AMD64 下载 `windows-amd64.zip`，Linux x86_64 下载 `linux-x86_64.tar.gz`。两个包都附带原生 Rust 主机工具、Ozone 脚本、示例工程和中文 README。
- 解压后，现有固件按 README 的「接入已有工程」配置；示例工程已经指向包内的 bin 目录。分析已有 ELF 无需安装 Rust 或 Python。
- 完整桌面交互已在 Linux 版 Ozone 3.40j 验证。Windows 包在原生 Windows 环境构建并运行主机测试，Windows Ozone 图形交互和实物探针尚未验证。
- SHA256SUMS.txt 提供两个压缩包的 SHA-256 校验值。

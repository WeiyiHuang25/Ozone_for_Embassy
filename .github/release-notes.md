v0.2.0 新增 **Embassy Project Setup**。打开配置器，选择已有的 Ozone 工程，即可沿用向导中选定的 ELF，无需手动合并调试回调。

1. Windows AMD64 下载 ZIP，双击 `bin/embassy-elf.exe`。Linux x86_64 下载 tar.gz，在解压目录运行 `./bin/embassy-elf`。
2. 点击 **Select Ozone Project…**，选择当前工程的 `.jdebug`。核对固件和回调后点击 **Apply to Project**。配置器会在同目录备份原文件。
3. 在 Ozone 中重新打开原工程。检测到 Embassy 并成功加载插件后，点击 **Embassy Tasks** 查看任务等待链和跳转源码。

采用 GUI 接入的工程会记住所选文件。同目录包含多个工程时，重新下载或热重载无需再次选择。v0.1.0 的手动接入工程请参考新版 README 的迁移说明。

支持小端 Cortex-M 上的 `embassy-executor 0.10.0`。主机程序在两个平台原生构建并运行测试；桌面集成已在 Linux 版 Ozone 3.40j 验证，Windows Ozone GUI 和实物探针尚未验证。两个下载包的 SHA-256 见 `SHA256SUMS.txt`。[中文使用说明](https://github.com/WeiyiHuang25/Ozone_for_Embassy/blob/v0.2.0/README.md)

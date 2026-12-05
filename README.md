# Ozone for Embassy

在 SEGGER Ozone 中查看 Rust Embassy 任务，沿挂起的 Future 找到业务代码或依赖库中实际等待的 `.await`。v0.2.1 新增 **Embassy Project Setup**：选中已有的 `.jdebug`，预览后应用，就可以继续用原工程调试。使用已编译的固件 ELF 无需改动固件，也无需安装 Rust、Python 或 Node.js。

## 下载

按**运行 Ozone 的电脑**选择发行包。两个包均包含配置器、ELF 分析器、Ozone 脚本、示例工程和本说明。

| 主机系统 | v0.2.1 发行包 | 解压后的启动入口 |
| --- | --- | --- |
| Windows AMD64（x64） | [下载 Windows ZIP](https://github.com/WeiyiHuang25/Ozone_for_Embassy/releases/download/v0.2.1/Ozone-for-Embassy-v0.2.1-windows-amd64.zip) | 双击 `bin/embassy-elf.exe` |
| Linux x86_64 | [下载 Linux tar.gz](https://github.com/WeiyiHuang25/Ozone_for_Embassy/releases/download/v0.2.1/Ozone-for-Embassy-v0.2.1-linux-x86_64.tar.gz) | 在解压目录运行 `./bin/embassy-elf` |

解压到准备长期保留的位置，保留包内的 `bin/` 和 `ozone/` 目录。业务工程和固件 ELF 可以留在原处。如需校验下载，可用 Windows PowerShell 的 `Get-FileHash -Algorithm SHA256 <压缩包>`，或在 Linux 将校验文件和压缩包放在同目录后运行 `sha256sum --ignore-missing -c SHA256SUMS.txt`。[SHA-256 校验文件](https://github.com/WeiyiHuang25/Ozone_for_Embassy/releases/download/v0.2.1/SHA256SUMS.txt)

## 接入已有工程

1. **选择工程。** 保存 Ozone 中的工程修改，启动上表中的程序，点击 **Select Ozone Project…** 选择平时使用的 `.jdebug`，也可以把文件拖入窗口。配置器会读取 Ozone 向导中已经选好的固件路径。
2. **核对预览。** 检查 **Firmware** 和 **Existing callbacks**。展开 **Preview updated project file** 可以查看即将写入的完整脚本。如果使用自定义自动化端口或工具栏，展开 **Ozone settings** 核对端口和按钮位置。
3. **应用并重新打开。** 点击 **Apply to Project**。配置器保留现有设备设置和回调，备份原文件，然后更新选中的工程。在 Ozone 中重新打开同一个 `.jdebug` 即可。即使同目录有多个工程，后续下载和热重载也会继续使用你选中的这一个。
4. **验证效果。** 检测到 Embassy 且带索引的 RTOS 插件加载成功后，工具栏出现 **Embassy Tasks**。未接设备时可以在 RTOS 窗口的 **Embassy diagnostics** 查看版本和静态诊断。要看到任务，连接设备，让 executor 启动任务，再暂停目标。

GUI 适用于 `OnProjectLoad` 中用单个字面路径 `File.Open("…")` 打开固件的标准工程。若工程动态计算路径或在启动时打开多份固件，请使用[手动接入](#手动接入)。临时在 Ozone 中另选 ELF 时，配置器保存的工程路径仍指向原固件。

### 备份、恢复与旧版工程

- **恢复工程。** 配置器在原文件旁保存 `工程名.jdebug.embassy.bak`。重名时新备份带数字后缀。关闭工程后，将对应备份复制回原 `.jdebug` 即可恢复接入前的内容。
- **重复接入。** 已配置的工程会收到提示。若预览期间其他程序修改了工程，重新选择文件即可查看最新预览。配置器会把主机工具和插件脚本的位置写入工程；如果以后移动安装目录，需要同步更新这些路径。
- **从 v0.1.0 迁移。** 已手动接入旧版的工程可以继续使用旧配置。要改用 GUI，请选用接入前的工程副本或版本控制中的原始 `.jdebug`，先保留之后新增的业务调试设置，再用 v0.2.1 接入。GUI 会识别已有的 Embassy 代码，不会自动将旧脚本升级为新模板。

接入后，可直接阅读[查看任务与等待链](#查看任务与等待链)和[重新编译与热重载](#重新编译与热重载)。没有现成工程时，可以先[运行示例](#运行示例)。

## 支持范围

| 项目 | 当前范围 |
| --- | --- |
| 调试器与主机 | 已在 Linux 版 SEGGER Ozone **3.40j** 验证。独立窗口使用桌面图形环境，Linux 构建启用了 X11 和 OpenGL。Windows AMD64 提供原生构建；Windows 上的 Ozone 图形交互及其他 Ozone 版本尚未验证。 |
| 目标固件 | 当前支持 **32 位小端 ARM Cortex-M**。示例使用 STM32F407VG；芯片型号、工程名和业务任务名称均不参与 Embassy 检测。 |
| Executor | 已支持 `embassy-executor 0.10.0`。分析器从 ELF 保留的 crate 路径识别版本。遇到其他版本或版本不明时，会提示并尝试最新已支持的解析器，再按 ELF 中的实际布局校验。 |
| 调试信息 | 完整功能依赖链接后 ELF 中的任务池类型、Future 状态布局和源码行信息（DWARF）。建议保留与上板固件同一次构建的、未剥离调试信息的 ELF。裸 `.bin` 或 `.hex` 缺少这些信息。 |
| 验证方式 | 已用 Ozone 3.40j 检查工程隔离、按钮及源码跳转；嵌套等待与并发分支使用示例固件和 QEMU 暂停时的 RAM 快照验证。尚未用实物探针验证。 |

## 运行示例

示例面向 STM32F407VG。**使用发行包**时，主机程序已编译好，只需在解压目录执行以下命令编译示例的两个固件。这一步需要 Rust 和 Cargo。

```sh
rustup target add thumbv7em-none-eabihf
cd examples/two-awaits
cargo build --locked --bins
```

**从仓库源码使用**时，先在仓库根目录运行下列命令生成主机工具，再按上面的步骤编译示例。使用 GUI 接入自己的已有固件时，只需构建主机工具。Linux 的可执行文件位于 `analyzer/target/release/embassy-elf`，Windows 文件名为 `embassy-elf.exe`。

```sh
cargo build --release --locked --manifest-path analyzer/Cargo.toml
```

### 打开示例工程

打开 [two-awaits.jdebug](examples/two-awaits/two-awaits.jdebug)，再打开 **View → RTOS**。工程会自动分析 ELF 并加载匹配的插件。正常情况下，工具栏出现 **Embassy Tasks**。此时即使没有连接设备，也可以在 **Embassy diagnostics** 中看到 executor 和解析器版本；**Embassy tasks** 为空是正常现象。静态索引知道有哪些任务槽，实际启用了哪一槽、停在哪一行要从目标 RAM 读取。

### 对照两个断点检查结果

连接匹配的目标，启动调试并运行到第一个 `bkpt()`。在 RTOS 表里找到名字以 `worker[0]` 结尾的任务，再继续到第二个断点。两次停下时任务实例相同，**Saved await site** 会先后指向下面两行。示例声明了两个槽，只启动了第一个，因此表里只出现一个 worker。[示例源码](examples/two-awaits/src/main.rs)

| 停止位置 | worker 当前保存的等待点 |
| --- | --- |
| 第一个 `bkpt()` | `FIRST.wait().await` |
| 第二个 `bkpt()` | `SECOND.wait().await` |

想试源码跳转时，点击 Ozone 工具栏的 **Embassy Tasks**，在左侧选中 worker，双击右侧 **Active await** 中带下划线的文件行号。对应文件会在发起调试的 Ozone 窗口内打开。

## 查看任务与等待链

### RTOS 总表：先找到任务

打开 **View → RTOS**，在 **Embassy tasks** 中按任务名和池槽定位实例。表里列出已启动且头部可解析的任务，空闲槽和已经结束的实例会被省略。

| 列名 | 如何解读 |
| --- | --- |
| **Task** | 任务名。多实例池用从零开始的槽号区分，如 `worker[0]`、`worker[1]`。 |
| **Task header** | 此实例的 `TaskHeader` 地址，可用于核对具体槽。 |
| **Executor** | 此任务所属 executor 的地址，可用于区分执行器。 |
| **Scheduler state** | `Queued` 表示已进入运行队列，`Not queued` 表示队列标志未置位。执行器可能已经取出任务并正在 poll，仅凭这列无法判断任务阻塞原因。 |
| **Saved await site** | 顶层任务 Future 最近一次保存的挂起位置。如果恰好停在一次 poll 中，这一列可能仍指向上一次挂起处。 |

### Embassy Tasks 小窗：沿着等待点跳进源码

1. 点击工具栏 **Embassy Tasks**，在左侧 **Tasks** 里选择一个实例。再次点击工具栏按钮会聚焦已有小窗。
2. 在右侧用 **+ / −** 展开或折叠 **Future / Branch**。**Active await** 是这一层 Future 自己挂起的位置；**Awaited from** 是父层等待这个 Future 的调用行。要找“业务代码在哪里等它”，双击 **Awaited from**。根任务没有父调用行。
3. 对于可识别的 `embassy_sync::signal::Signal::wait()`，**Signal** 显示等待对象的地址。可在 Ozone 中求出发送方所用 Signal 的地址，核对两者是否为同一个对象。已用 `embassy-sync 0.8.0` 验证。空白表示没有识别到对应捕获；`Unavailable` 表示已识别但无法读出有效地址。
4. 目标再次暂停时，小窗自动更新。继续运行或断开连接会清空上次数据；保持暂停时也可点 **Refresh** 重读。打开小窗无需同时打开 SmartView。

例如在嵌套示例的第一个停止点，`worker` 在 `nested.rs:32` 等 `receive()`，`receive` 在第 27 行等 `left()`，`left` 在第 17 行等 `LEFT`。选中 `left` 后，双击 **Active await** 应到第 17 行，双击 **Awaited from** 应到第 27 行。这样可以分别核对等待对象和调用者。[嵌套示例源码](examples/two-awaits/src/bin/nested.rs)

### SmartView：在 Ozone 内查看单个槽

打开 **View → SmartView**，选择 Embassy 对应的任务页。下拉框按 ELF 中发现的槽生成，可能包含尚未启动的槽；选择后会显示相应状态。它只读取所选槽的等待链，包含可确认的依赖库源码、并发分支和 **Signal address**。RTOS 表的选中项与 SmartView 页分别选择。在 3.40j 的 SmartView 中，行号以文本显示；需要双击跳转时使用 **Embassy Tasks** 小窗。

### 并发等待与可见深度

插件能沿有 DWARF 描述的内嵌 async 函数和 async 块向下展开，并识别 `embassy-futures` 两至五路的具名 `select` 和 `join` 类型。并发等待可能有多个有效分支，各分支共享外层的 `select(...).await` 或 `join(...).await` 调用点。`join` 中已经完成的分支会省略。

要检查这些场景，把示例工程 `EmbassyOpenFirmware` 中固件路径的末尾从 `debug/two-awaits` 改成 `debug/nested`，重新打开工程并依次运行到四个 `checkpoint()`。也可以复制一份 `.jdebug` 在同目录中单独使用。

| 停止点 | 在 worker 详情中应看到 |
| --- | --- |
| 1 | `worker → receive → left`，最终等待 `LEFT` |
| 2 | `select` 的左右分支分别等待 `LEFT` 和 `RIGHT` |
| 3 | `join` 两个分支都在等待 |
| 4 | `join` 左分支已完成，只剩右分支 |

手写 `poll`、间接持有的 Future、被优化掉的类型或源码信息，都可能让等待链停在最后一个可确认的调用点。静态分析最多向下处理 16 层，每个候选任务存储布局最多处理 1,024 个子描述。同一行的多个 `.await` 也可能只有一个行号。等待链描述暂停时保存的状态；要判断哪个生产者应该唤醒它，仍需结合发送端代码或其他调试数据。

## 重新编译与热重载

重新编译固件后，正常下载流程若触发 `BeforeTargetDownload`，工程会自动重新检查同一路径的 ELF。**断开设备时替换了 ELF**，或需要明确重新导入当前路径时，在 Ozone 控制台执行：

```c
Script.Exec("EmbassyReload")
```

命令会重新打开工程中配置的 ELF，并刷新插件。仅覆盖磁盘文件不会刷新当前会话。在已连接的调试会话中，重新打开 ELF 可能按工程启动设置复位目标并下载固件；如果修改的是 `.jdebug` 中的路径或开关，应重新打开工程以载入脚本。[Ozone User Guide，下载流程与工程事件](https://www.segger.com/downloads/jlink/UM08025)

分析器校验 ELF 内容、解析器实现和生成脚本。相同构建复用完整的缓存；固件变化或生成脚本损坏时重建索引。新构建缺少 DWARF 时会丢弃旧的行号。重新加载同一工程不会重复添加按钮。

## 诊断与读取开销

**导入时**，主机分析器从 ELF 提取任务池地址、槽间距、任务头布局，以及 Future 状态值与源码行之间的映射。这一步不读目标内存。版本受支持且静态映射完整时静默加载。版本无法验证、布局或等待行不完整时，导入阶段用一个对话框汇总；详细原因和实际选用的解析器在 **Embassy diagnostics** 中。已加载且未改变的索引在常规刷新时不会反复弹窗。

**暂停时**，RTOS 表按已知槽读取任务头，对已启动且可映射的任务读取顶层 Future 状态。SmartView 另读所选槽的嵌套状态；独立小窗刷新时临时加载详情脚本，导出当前各任务的等待链，再恢复常规 RTOS 表。识别出的 Signal 捕获在 Cortex-M 上每个读取一个 4 字节指针。任务跟踪链会校验 RAM 范围并在环路或 1,024 个节点处停止。读取量随槽数和分支数增加，无需扫描整片 RAM。遇到解码失败，每个已加载的脚本实例最多在控制台输出一次 `Embassy warning:`，后续重载会重新开始计数。

## 常见问题

| 现象 | 检查方法 |
| --- | --- |
| 打开工程，任务表为空 | 离线时先看 **Embassy diagnostics**。在线时让 executor 完成 spawn，再暂停；刚复位时业务任务可能尚未创建。 |
| 工具栏缺少 **Embassy Tasks** | 确认打开的是集成了回调的 `.jdebug`，两个开关均为 1，并检查 `Process.Exec` 的主机程序路径、输出目录写权限和生成的 RTOS 脚本是否加载成功。 |
| 有按钮，点击后没有小窗 | 检查 `EmbassyOpenPanel` 使用的程序路径、图形桌面和自动化端口。示例使用 `localhost:19200`。若运行多个 Ozone 实例，可用不同的 `-port` 启动各实例，并在各自的 `EmbassyOpenPanel` 中填写同一端口。3.40j 的小窗打开期间占用该实例的自动化连接；关闭占用连接的其他客户端后重试。[SEGGER 自动化接口说明](https://kb.segger.com/Connecting_to_Ozone%27s_Automation_Socket_Interface) |
| 任务可见但行号为 `Unavailable`，或只有外层 | 查看 **Embassy diagnostics** 与控制台。优先使用同一次链接保留了完整 DWARF 的 ELF；如果可以重新构建，示例的 `[profile.dev]` 使用 `debug = 2`。即使有行号，编译器也可能省略部分子 Future 的布局。 |
| 双击没有打开文件 | 在独立小窗双击带下划线的文件行号，并保持目标暂停。确认 Ozone 能找到 ELF 记录的那一版源码（含 crate 依赖），必要时修正工程的源码路径映射。SmartView 中的文本不提供此交互。 |
| 换固件后仍看到旧路径，或提示 `ELF mismatch` | 核对所选工程、其中的 `File.Open` 和当前配置的输出目录，然后执行 `Script.Exec("EmbassyReload")`。 |
| 确实使用了 Embassy，却没有识别提示 | 已接入回调的工程也需要至少一项可辨识证据，如 executor 符号、任务池类型或 crate 路径。完全剥离的 ELF 可能无法识别；自定义任务存储也可能缺少可发现的静态池。 |

## 手动接入

插件按 **`.jdebug` 工程启用**。把集成代码放进需要 Embassy 支持的工程即可；其他工程无需改动，也不会因为电脑上装有分析器而出现按钮。下面各项均可在 [完整工程模板](examples/two-awaits/two-awaits.jdebug) 中按函数名找到。

直接使用模板时，分析器只查看 `$(ProjectDir)` 这一层的 `.jdebug` 文件。只有一个时自动使用；多个时弹出英文 **Select Ozone Project**，请选择当前打开的工程。取消后本次会话不启用任务插件；重新打开工程可再选。下载和显式重载沿用本次选择。请配套使用同一版本的模板和主机程序。

1. **保留现有调试配置。** 沿用项目自己的 `Project.SetDevice`、探针、目标接口、速度和启动流程。复制模板中的全部 `static int Embassy...` 声明及 `Embassy...` 函数。在现有 `OnProjectLoad` 中初始化 `EmbassyEnabled = 1`、`EmbassyUseAnalyzer = 1` 和 `EmbassyPanelButtonPosition = 1`。已有固定自定义按钮的工程先注册这些按钮，再把最后一个值设为已有按钮数加一。3.40j 按位置移除按钮。
2. **沿用向导的固件选择。** 分析器识别标准 `OnProjectLoad` 中的 `File.Open("…")`。要同时使用模板的离线 `EmbassyReload`，将向导填好的这一条命令移到模板的 `EmbassyOpenFirmware` 中并返回其结果，原位置改为调用 `EmbassyOpenFirmware();`。工程只需保留一处固件路径，支持绝对路径、工程相对路径、`$(ProjectDir)`、含空格路径和没有扩展名的 ELF。不会递归搜索磁盘。若工程动态选择固件、加载多份 ELF 或使用自定义变量，请将 `EmbassyRefresh` 中两次分析调用的参数改为直接传入所需的 `INPUT_ELF OUTPUT.js`，保持现有 `File.Open` 与分析器指向同一份固件，并让 `EmbassyReload` 使用该工程的重载逻辑。
3. **设置主机程序与脚本路径。** `EmbassyRefresh` 和 `EmbassyOpenPanel` 中的 `Process.Exec` 都要指向同一个主机可执行文件（Windows 构建的文件名为 `embassy-elf.exe`）。同时调整对 [Embassy.js](ozone/Embassy.js) 和 [Inactive.js](ozone/Inactive.js) 的引用；工程降级或停用时会用到它们。
4. **给每个同时运行的调试实例及构建配置独立的可写输出目录。** 示例使用 `$(ProjectDir)/target/ozone/`。如果移动它，请同步替换生成脚本、CSV 和 `File.SaveCopyAs` 的目标路径。3.40j 模板中的 `File.SaveCopyAs` 目标使用相对于工程的字面路径，例如 `target/ozone/Embassy.generated.smartview.js`。
5. **合并事件回调。** 如果工程已经定义下表中的函数，把模板里的调用或函数体合并进去，每个回调保留一个定义。保存并重新打开 `.jdebug`，检查 **Embassy diagnostics** 和工具栏按钮。

| Ozone 回调 | 应合并的行为 |
| --- | --- |
| `OnProjectLoad` | 初始化上述配置并打开业务 ELF |
| `AfterProjectLoad` | 调用 `EmbassyRefresh(1)`，导入时执行静态检测 |
| `BeforeTargetDownload` | 调用 `EmbassyRefresh(0)`，下载前检查是否重新编译 |
| `AfterTargetHalt` | 通知已打开的小窗读取本次暂停的任务 |
| `BeforeTargetResume`、`AfterTargetDisconnect` | 让小窗清除上一次暂停的数据 |

### 启用、禁用与基础模式

| 当前工程的配置和检测结果 | 在 Ozone 中看到什么 |
| --- | --- |
| ELF 可识别为 Embassy，两个开关为 1，带索引的 RTOS 脚本加载成功 | 显示 **Embassy Tasks** 按钮。源码映射不完整时仍可查看已确认的部分。 |
| `EmbassyEnabled = 0`，检测到 Embassy | 导入时提示可以启用插件。任务插件和按钮保持关闭。 |
| `EmbassyUseAnalyzer = 0`、`EmbassyEnabled = 1`，Ozone 能解析 `TaskHeader` | 启用纯 Ozone 基础模式：检查可识别静态池的第一个槽，并在可用时沿任务跟踪链枚举。版本和等待行号未验证，没有独立小窗。 |
| 分析器失败，Ozone 仍能识别 Embassy 类型 | 回退到基础任务发现，控制台及导入提示提供线索。 |
| 当前 ELF 无 Embassy 证据 | 不激活任务插件。通过本工程重载入口换成这种固件时，移除已有按钮并关闭详情小窗。 |

禁用提示由接入工程的回调产生。需要手动诊断基础模式时，也可在 Ozone 控制台执行 `Project.SetOSPlugin("/absolute/path/to/ozone/Embassy.js")`。日常使用工程回调可以保留自动检测和重载行为。

## 生成文件与开发验证

GUI 接入的工程将索引写到工程目录的 `target/ozone/<工程标识>/`；手动示例默认使用 `examples/two-awaits/target/ozone/`。

| 文件 | 用途 |
| --- | --- |
| `Embassy.generated.js` | 该 ELF 的 RTOS 任务索引和解码脚本 |
| `Embassy.generated.smartview.js` | SmartView 的单槽等待链页面 |
| `Embassy.generated.panel.js` | 独立小窗导出详情时使用的解码脚本 |
| `Embassy.generated.project.json` | 手动模板使用的工程选择记录。GUI 已将工程文件名写入调用参数，无需此文件 |
| `embassy-panel.csv` | 小窗上次导出的暂停快照；当前有效性由工程会话确认 |

也可在 Ozone 外单独生成索引。以下命令从仓库根目录运行，分别给两个示例生成脚本，然后验证普通等待和嵌套分支。这里的分析器退出码是与工程脚本约定的结果码；成功生成索引也会返回非零值。

```sh
bin=analyzer/target/release/embassy-elf
fw=examples/two-awaits/target/thumbv7em-none-eabihf/debug
out=examples/two-awaits/target/ozone

"$bin" "$fw/two-awaits" "$out/Embassy.generated.js"
"$bin" "$fw/nested" "$out/Nested.generated.js"

node tests/check-runtime.cjs "$out/Embassy.generated.js" "$fw/two-awaits"
node tests/check-smartview.cjs "$out/Nested.generated.smartview.js" "$fw/nested"
```

退出码 `20` 表示未发现 Embassy，`21` 表示用户取消了工程选择。`32–35` 表示已生成，`96–99` 表示命中缓存（对应生成码加 64）。在 `32` 的基础上，版本不明或未受支持加 1，映射不完整加 2。`1` 表示执行错误，原因写入标准错误。

两个 JavaScript 测试需要 Node.js 和 GNU `nm`。在命令末尾可分别追加两个或四个从 `__sbss` 开始的 RAM 快照文件，顺序对应示例中的停止点。以下额外检查分别覆盖主机小窗的数据解析和源码地址处理，以及同路径热重载、缓存修复、版本回退和缺失 DWARF 后的恢复。后者使用 Python 3.10+、已编译的 release 分析器和上文安装的 Rust 目标。

```sh
cargo test --locked --manifest-path analyzer/Cargo.toml
python3 tests/check-reload.py
```

Ozone 脚本 API 可参阅随 3.40j 安装的 UM08025，工程事件见 §6.1.4，RTOS awareness 见 §6.3，SmartView 见 §6.4。执行器的数据结构可对照本版使用的 crate 源码。[SEGGER Ozone User Guide](https://www.segger.com/downloads/jlink/UM08025) · [embassy-executor 0.10.0 raw 模块](https://docs.rs/crate/embassy-executor/0.10.0/source/src/raw/mod.rs)

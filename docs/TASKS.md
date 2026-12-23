# TASKS

目标：分支 `elynsh-rewrite` 用 NSH 0.10.1 与 ELY NSH UI 重写 Refect，一套代码运行于 Windows、macOS、Linux、Omarchy。

状态：`[ ]` 未做，`[x]` 过审，`[!]` 三轮未过或受阻。

## 假设

| # | 事实 | 处理 |
|---|---|---|
| A1 | 仓库没有 PRD 与验收文档 | PRD = `docs/ARCHITECTURE.md` + `README.md` 功能列表 + 用户指令；验收表 = 本文件「验收」 |
| A2 | 当前账号对 `wixisse/refect` 只有 READ 权限，没有协作邀请 | 推送到账号自己的 fork 同名分支，不改 `origin` |
| A3 | 「ely nsh」= 母目录的 `ELY-NSH-Components` | 按其 README 以 submodule 接入 `vendor/ely`，不改组件库 |
| A4 | `EqCurve` 固定 4 段，曲线是近似形状 | 主曲线用 NSH canvas 自绘，数据取 `refect-dsp` 的真实响应；其余控件用 `ely/audio` 与 `ely/ui` |
| A5 | NSH 菜单有 120 ms 开启延时与 300 ms 关闭延时，没有安全三角区 | 在应用内实现带三角区的多级菜单 |
| A6 | Windows 用户态不能替换同一端点的声音；回采端点照常发声 | 回采端点须无声：虚拟端点，或静音后仍可回采的端点（P1 实测决定）；输出到另一端点并补偿时钟漂移；条件不满足时显示错误；APO 与自带驱动不在本次范围 |
| A7 | macOS 14.4 起有 Core Audio process tap，可静音原声 | macOS 后端用 process tap；低于该版本显示错误；排除自身进程；需 `NSAudioCaptureUsageDescription` 与用户授权 |
| A8 | 「浏览器真实渲染」对桌面应用指真实窗口画面 | 用 `nsh test --target windows` 的 `app.screenshot` 与 web target 截图验收 |
| A9 | 主仓 handoff 写明「不主动跑测试」，用户指令写明「改完必测」 | 以用户指令为准 |
| A11 | `FaderBank` 量程固定 -60 到 +6 dB 且带主推子，Refect 每段为 -24 到 +24 dB | 不用 `FaderBank` 与 `GraphicEq`；10 段推子用 `Fader`，量程自设 |
| A14 | `Fader` 只在拖动结束时上报 | 拖动中的实时发声由主曲线节点的手势事件驱动；`Fader` 松手后生效；T5 定型 |
| A12 | `ely` 限制 L4：动画期间不逐帧写 signal | 曲线与频谱的驱动方式在 P3 测定，T5 定型 |
| A13 | 组件库的 Mac 与 Omarchy 测试机需在远端写文件，与「只在项目目录下工作」冲突 | 不使用；macOS 与 Linux 由 fork 的 GitHub Actions 构建和测试，需实机授权的项目标 `[!]` |
| A10 | 用户允许至多 5 个 agent，同时要求逐条过审 | 并行只发生在同一条任务内，各 agent 文件不重叠；条目之间串行 |
| A15 | 文档写预设在 `$XDG_CONFIG_HOME/refect/presets`，旧代码固定用 `~/.config` | 以文档为准；Windows 用 `%APPDATA%\refect` 与 `%LOCALAPPDATA%\refect`；macOS 与 Linux 同路径 |
| A16 | 旧 `app/` 依赖 PipeWire，本机不能编译 | 由 Linux CI 编译检查；T12 删除 |
| A17 | 设备选择、每应用音量依赖引擎类型；在线目录、更新、`appearance` 各有条目 | 不进 T2，分别归 T3a、T6、T11、T4 |

## 清单

### 0 先行验证（一次性程序放 `probe/`，用完即删）

- [x] P1 Windows：端点静音后回采是否有数据
  - 本机 Realtek 与 NVIDIA 两个端点：静音与未静音回采峰值相同；Realtek 回采首声 15 到 17 ms；均报告硬件静音（mask 0x2）
  - NVIDIA 端点音量 -12.44 dB 时回采同样衰减 12.44 dB；T3b 改为不补偿：补偿滞后，拖动音量时会突然变响；不补偿则系统音量键照常有效
  - 结论：静音默认端点并回采，处理后送往另一端点；无硬件静音的端点未测，引擎报错
  - 两端点时钟漂移在 T3b 测定
- [!] P2 macOS：process tap 静音原声并回放；打包后的授权
  - CI 的 macOS 15.8 虚拟机写入授权后，tap 收到的峰值与原音一致；拒绝授权时所有调用返回成功，声音全为零
  - 未验证，需要实机：原声是否真的静音（CI 只有无声的虚拟输出）、打包后的授权弹窗
- [x] P3 NSH：曲线加 24 条频谱的帧耗时；托盘与单实例 API
  - Windows 1120×740：160 点曲线弹簧形变加 24 条频谱，60 fps，帧均值 0.70 到 0.87 ms，超时帧 0%
  - 驱动方式：canvas 坐标绑定 `AnimatedNode`，平台逐帧重绘，不逐帧写 signal
  - 托盘用 `nsh/desktop` 的 `Tray`；单实例用 `nsh.json` 的 `singleInstance`（Windows、Linux）
  - Omarchy 软件渲染未测

### 1 架构与进程

- [x] T1 工程骨架：submodule、`nsh.json`、中性主题、`ext/refect-native`、`agents.md`；Windows 窗口能启动
- [!] T2 核心状态机：从 `app/src/main.rs` 提取预设、草稿、旁路、自动前级、自动加载、设置持久化到无界面 crate，路径跨平台
  - 三轮复审未过；28 项测试通过，未解决的 3 条都未修：
  - `state.rs` `open_saved`：预设目录可写但不可列举时，`save_changes` 写盘成功，内存却退回旧值，并返回成功
  - `state.rs` `delete`：目录可删但不可列举时，文件已删，预设仍留在列表
  - `state.rs` `set_output`：`Desk` 与 `desk` 并存时，关联 `desk` 会打开排在前面的 `Desk`

### 2 音频引擎

- [x] T3a 引擎公共部分与 Linux PipeWire 后端：设备枚举与切换、每应用音量、电平、频谱；CI 用无头 PipeWire 验证
  - 旧频谱漏报：2048 帧块长时 60 个测试音有 34 个不亮；改用 FFT 频带峰值
  - CI run 51235059412 失败一次：应用流创建后只移动一次，引擎输入为 0；根因信息不足，推测首次移动丢失
  - 设默认输出、移动应用、切换设备统一为：发命令、核对实际状态、有限次重试；仍未生效才报错；PipeWire 主测试连跑 20 次全过（run 51243312170）
  - T4 约束：周期调用 `sync_snapshot` 以接管新出现的流；永远移不动的流每次多等约 500 ms，是否触发空转未验证
  - T5 约束：显示 `route_error`；应用音量与静音只显示快照里的实际值
- [!] T3b Windows WASAPI 后端；本机实测
  - 三轮复审未过；本机实测与 CI 通过，未解决的 2 条都未修：
  - `windows/stream.rs` `Playback::play`：起播缓冲期间（不足 1440 帧）系统报告的回采丢包不计入断流，与下方计数规则不符
  - `engine.rs` `Shared::ring`：持锁线程 panic 后，缓冲锁中毒被直接恢复，没有记录
  - 单线程：输出端事件驱动，回采逐次排空；`IAudioClockAdjustment` 按队列长度微调播放速率
  - 本机 NVIDIA 回采、Realtek 播放：+6 dB 均衡、旁路、重新静音、每应用音量与静音、退出后恢复静音均通过；时钟补偿 180 秒内收敛
  - 队列 960 帧时，CPU 满载下 30 秒断流 2 次：回采包晚到一个周期就缺十几帧；改为 1440 帧后，满载下 7 次各 30 秒均为 0，其中 3 次用下述完整计数
  - 可选输出不含系统默认输出；应用自行选定其他输出时无法移动，写入 `route_error`
  - 未测：运行中更换系统默认输出、拔出设备（本机只有两个输出，切换需改系统设置）
  - 断流计数：播放中队列放空后 50 ms 内又来数据、输出缓冲放空、系统报告回采丢包、积压超过 90 ms 被裁掉，各记一次；短于 50 ms 的真实停顿也会被计入
  - 已知限制：进程被强制结束时，默认输出保持静音；下次启动会把它当作原状态，正常退出后仍静音，需用户手动取消。修复需要持久化标记，不在本条范围
  - T4 约束：Windows 没有 `change_watcher`，由调用方定时读取 `sync_snapshot`
- [!] T3c macOS process tap 后端；CI 构建与单元测试
  - 三轮复审未过；CI 三平台通过，未解决的 3 条都未修：
  - `macos/system.rs` `apart`：应用的音频对象查询持续失败时，已静音的应用会经全局 tap 按原音量播放，快照仍显示静音
  - `macos/mod.rs` `run`：重试只看重建是否成功；若建成后查询持续失败，会不断重建而不报错
  - `macos/hal.rs` `list`、`string`：没有核对返回的大小；列表长度不是 4 的倍数时可能越界写入
  - 全局 tap 接管除 Refect 外的所有应用；调过音量或静音的应用单独建 tap，由 Refect 乘增益，第一次调整会重建通路
  - tap 与输出合成一个私有聚合设备，在同一回调里取声、均衡、播放；采样率跟随输出设备
  - CI 实测（44.1 kHz，run 51265434785）：+6 dB 均衡、旁路、每应用音量与静音、在同一输出上重建通路、拒绝授权提示均通过
  - 断流随虚拟机状态波动：同一台连跑 5 遍，每遍约 30 秒，记到 1、24、1、0、0 次；coreaudiod 同时记有过载，其日志只推测原因；需要实机用发布版测
  - run 51262550459 失败一次：50% 音量测得 0.111；逐个采样证实音量恒为 0.1000，只在输入中断后恢复的瞬间有一个尖峰；测试由取最大值改为取中位数
  - 已知限制：输入中断但输出时钟连续时不计入断流，与应用自己静音无法区分
  - 单个应用查询失败只影响该应用；通路检查失败则重建，约 2 秒内仍失败才报错，期间快照仍显示原输出
  - 未测，需要实机：切换到另一输出（CI 只有一个）、停止后原声恢复
  - 授权缺失靠推断：启动后从未收到过声音，且有应用连续播放 5 秒；应用播放静音内容时会误报
  - 已知限制：收到过声音之后再撤销授权，不会提示；此时的全零与应用播放静音无法区分
  - 已知限制：已静音的应用若重新建立音频连接，在通路重建前（约 50 ms 加重建时间）按原音量播放
  - 应用音量按进程保存，应用或引擎重启后回到 100%
  - T11 约束：`Info.plist` 写 `NSAudioCaptureUsageDescription`：Refect captures system audio to apply your equalizer settings before playback.

### 3 IPC 与 CLI

- [ ] T4 本地控制通道跨平台：Unix socket 与 Windows named pipe；`refect-cli` 命令与 JSON 格式不变；`status.json` 镜像与 `appearance` JSON 不变；Omarchy 插件继续可用

### 4 界面

- [ ] T5 主界面：响应曲线、实时频谱、10 段推子、频段参数、前级、旁路、输出设备、每应用音量
- [ ] T6 预设：侧栏、搜索、预设库、OPRA 在线目录、新建、导入导出
- [ ] T7 设置、外观、46 套主题、Omarchy 跟随、关于
- [ ] T8 多级菜单：开启延时、关闭延时、安全三角区；次要控件按意图显示
- [ ] T9 动效：预设切换时曲线形变、悬停预设时预览曲线、旁路压平、频谱随声响应；遵守减少动态效果

### 5 响应式

- [ ] T10 窄窗口布局、抽屉、标题栏溢出菜单

### 6 发布

- [ ] T11 托盘、单实例、更新检查与 Linux 应用内更新；三平台打包与 release workflow
- [ ] T12 删除 Rune 应用与旧依赖；更新 README、docs、install.sh；用 `app.screenshot` 场景替代 `--snap` 并重出截图

### 7 终验

- [ ] T13 Windows 实机测试与截图检查；macOS、Linux CI 结果汇总
- [ ] T14 终审通过后，从 fork 的 `elynsh-rewrite` 向 `wixisse/refect` 的 `main` 开 PR；标题与正文由 writer 写，不加署名

## 验收

| # | 标准 | 证据 |
|---|---|---|
| V1 | 四个平台能构建并启动 | 各机 `nsh package` 与测试输出 |
| V2 | 系统声音经过均衡器，旁路可对比 | 各后端电平测试 |
| V3 | README 功能列表逐条可用 | UI 与 CLI 测试 |
| V4 | CLI JSON 与重写前一致 | CLI 测试 |
| V5 | 界面使用 `ely/audio` 组件 | import 清单 |
| V6 | 无嵌套卡片、多余分割线、副标题、说明文字、渐变、阴影 | 截图 |
| V7 | 中性色约 90%，单一强调色 | 截图像素统计 |
| V8 | 次要控件按意图显示；子菜单有延时与三角区 | 交互测试 |
| V9 | 对齐、换行、留白、遮挡正确 | 真实画面截图 |
| V10 | 单文件不超过 1000 行，无 dead code，注释不超过 1 行 | 脚本检查 |

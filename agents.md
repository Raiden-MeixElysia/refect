# agents.md

Refect：系统级 10 段参数均衡器。分支 `elynsh-rewrite` 用 NSH 与 ELY NSH UI 重写，目标平台 Windows、macOS、Linux、Omarchy。进度见 `docs/TASKS.md`。

## 技术栈

- 界面：NSH 0.10.1，TSX。入口 `App.tsx` 启动会话并载入 `Main.tsx`（窗口）；测试只打开 `Main.tsx` 或 `test/Demo.tsx`（固定数据），否则会接管系统声音。模块在 `src/`，配置在 `nsh.json`。
- 组件：ELY NSH UI，submodule `vendor/ely`，只读，不改。音频控件优先取 `ely/audio`，其次 `ely/ui`。
- 主题：窗口跟随会话给出的 `appearance`，由 `src/look.ts` 换成设计令牌；`themes/refect.json` 用于会话就绪前。黑、白、灰加一种强调色。
- 原生代码：Rust。`ext/refect-native` 以 `refect-native` 模块导出给 TSX；`session.rs` 的会话线程独占状态机与引擎，`commands.rs` 处理命令并生成状态 JSON，`catalog.rs` 下载在线预设目录。
- 共享 crate：`crates/refect-core`（预设库、设置、状态机、主题与外观 JSON、本地控制通道、单实例锁，无界面）、`crates/refect-dsp`（滤波与预设格式）、`crates/refect-audio`（音频引擎：`engine.rs` 与 `devices.rs` 跨平台，每个平台一个后端目录）、`crates/refect-cli`（命令行）。
- 托盘与更新：`src/tray.ts` 让应用在关窗后留在托盘；`src/updates.ts` 用 NSH 内置的 `nsh/updater`，来源在 `nsh.json`。
- 发布：推送 `v<版本>` 标签后由 `.github/workflows/release.yml` 打包并写 `latest.json`；`nsh.json` 与 `Cargo.toml` 的版本要一致。
- Rust 工具链由 `rust-toolchain.toml` 固定为 stable，NSH 要求 rustc 1.97 以上。
- Rust 项目的构建统一用 [huacnlee/cargo](https://huacnlee.github.io/cargo/)：它替换 `~/.cargo/bin/cargo`，忽略 `CARGO_TARGET_DIR`，中间产物在 `~/.cargo/targets`。
- 图标在 `assets/`；`install.sh` 只用于 Linux，安装 `nsh package` 的产物、`refect-cli` 与 Omarchy 插件。

## 命令

- `git submodule update --init --depth 1`
- `nsh check`
- `nsh run`
- `nsh test shots.test.tsx --target windows --filter "the manual's"`：重出 `docs/images` 的截图
- `nsh test App.test.tsx`，真实窗口加 `--target windows`；不带文件名会连 `vendor/ely` 的测试一起跑
- `cargo test -p refect-core -p refect-dsp -p refect-audio -p refect-cli -p refect-native`
- `refect-cli` 端到端：先 `cargo build -p refect-cli`，再设 `REFECT_CLI` 为其路径，运行 `cargo test -p refect-native --test cli -- --ignored the_client`；期间不能有 Refect 在运行
- Linux 后端由 `.github/workflows/test.yml` 在无头 PipeWire 中测试
- macOS 后端由同一 workflow 在虚拟机测试；本机检查用 `cargo check -p refect-audio --tests --target aarch64-apple-darwin`
- Windows 后端在有两个输出的实机上测试：`cargo test -p refect-audio --test wasapi -- --ignored`，期间默认输出静音

## 界面规则

- 不嵌套卡片，不加多余分割线，不写副标题与说明文字。
- 中性色约占 90%，强调色只标核心操作与关键数据。不用渐变、霓虹色、复杂阴影。
- 次要控件在悬停、聚焦或操作时显示。
- 菜单用 `src/menu.tsx`；多级菜单的安全三角区在其中，不另写。
- 动画绑定 `AnimatedNode`，不逐帧写 signal；遵守减少动态效果。
- 用户可见文案由 writer 提供，原样写入。

## 代码规则

- 单文件不超过 1000 行，注释不超过 1 行，无 dead code。
- 错误必须暴露，不写吞错的兜底。
- 只改项目目录内的文件。

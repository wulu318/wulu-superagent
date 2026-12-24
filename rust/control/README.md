# 伍陆电脑操作与统一任务控制

## 当前内置入口

在 Windows x64 的本地对话输入框点「＋ → 电脑操作 · 检查记事本」。本次固定目标用于验证一条完整路径。无需安装专家套件、开启 MCP、配置模型或下载旧 helper。未找到内置程序时不显示入口。远程托管输入框不展示该能力。

用户选择任务 → 桌面主进程确认请求来自主窗口的主框架 → 启动一个 Rust 进程 → 检查记事本窗口 → 需要时展示系统确认框 → 再次检查 → 至多启动一次 → 检查结果。面板随进程回执更新。暂停、接管和恢复都由 Rust 驱动。接管后用户可手动打开记事本，恢复时重新检查。结束后收起。停止只中止本任务后续工作，不关闭已打开的应用。

### 执行与安全边界

- src/main/computerUse/desktopIpc.ts 独立于套件注册。只接受主窗口请求，限制一项活动任务。确认框默认取消。其他任务、过期序号、并发确认和窗口导航均不能复用一次确认。src/main/computerUse/controlDesk.ts 对无响应步骤限时 5 秒，等待输入上限 120 秒。程序关闭、渲染进程退出或页面导航时停止。
- rust/control/src/desktop.rs 的 --desktop 模式只接受带序号的 check、pause、resume、takeover、approve 和 stop。宿主负责停止子进程。没有传入路径、命令或正文的参数。通过 Windows FindWindowW 查询 Notepad 类名，可能匹配隐藏或同名窗口，不能证明前台状态及进程身份。仅从 GetSystemDirectoryW 返回的系统目录直接启动 notepad.exe。验证等待约 1.8 秒，慢启动会显示待人工核对。动作已经发出时不能保证撤回。
- 新入口不会启用旧服务。已有安装记录继续兼容，未安装用户不再自动获得旧电脑套件的本地市场推荐。无套件且无已选套件时隐藏快捷按钮。既有技能、连接器、外观和已保存配置不删除。旧用户的套件服务仍可能独立加载。内置任务的暂停不承担全局阻断旧工具的职责。
- 暂不开放模型直接触发。未迁移任意应用的点击、键盘、屏幕理解和输入抢占。现有对话外壳仍是 Electron 和 React。未来统一到原生任务栏和授权服务时应按操作能力迁移，保留旧 ID 到能力的映射、设置导出和逐项撤销，不强制迁移安装状态为授权。

### 开发、测试和回退

从仓库根目录运行 `cargo build --manifest-path rust/control/Cargo.toml --target-dir rust/control/target --release --locked` 后启动开发版。Windows x64 打包钩子另以 x86_64-pc-windows-msvc 目标构建并复制到应用 resources。需要 Rust stable 与 MSVC 工具链。其他平台不复制。命令行构建验证与安装包验证分别记录。

使用 `cargo test --manifest-path rust/control/Cargo.toml --locked` 和 `npx vitest run src/main/computerUse/desktopIpc.test.ts`。check.py 覆盖模拟审批、过期确认、接管和停止。Windows 上另执行只读窗口检查，不自动点击确认。--dry-run 模拟窗口，无参数模式保持旧协议。回退时结束本地任务并关闭应用，恢复桌面提交 11e852e 与相应客户端，不改动 SQLite、个人数据、套餐、技能、凭据或旧 helper。新模式不写任务历史。已创建的外部窗口由用户自行处理。

## 上一阶段兼容路径（非内置入口）

保留「专家套件 → 电脑操作」的安装、版本、卸载和授权入口。把常用操作放回对话。已装套件的用户在当前输入框流式执行区可点「我来接管」。它调用原停止任务回调，并通过独立 IPC 在当前用户的 computer-use-helper 目录原子替换 manual-control 标记。该目录下采用新适配器的所有会话在下一次工具检查时停下，包含未选中套件但已加载 MCP 的会话。既有运行中的旧脚本须先重启。按钮根据安装状态和会话状态展示，不代表正在捕获屏幕。

接管会清除当前适配器的应用授权。要继续，用户明确提出恢复后，由助手调用 resume_control，用户在确认框中点 Allow，然后按需重新授权应用。接管标记持久保留，每个新进程首次操作都需独立恢复授权。没有删除标记的模型工具。用户可以拒绝。恢复只放行后续新请求，不重放未完成动作。热键 Esc 仍由旧 Windows helper 检测，返回中断错误或写入中断标记后，当前 MCP 进程停止，不自动生成下一轮标识。Esc 与按钮的作用范围不同。

**边界** 只管内置适配器边界。检查与系统调用之间有竞态，已分发的动作、授权框和其他工具不保证立刻中止。现有 helper 未做真实桌面验收。标记采用普通用户目录，具备本地写权限的同权限进程可能修改。尚无独立权限服务、全局输入抢占、跨进程动作互斥、持久审计或密码保险库。模型可发起恢复请求，当前没有单独验证用户新消息，真正恢复需要用户通过对话框。启动确认不覆盖点击提交、键盘快捷键、外发、删除等全部路径。不能交给无人值守的敏感任务。

## 现有代码和本轮新增

| 环节 | 实际边界 |
|---|---|
| 安装 | src/main/ipcHandlers/kits/handlers.ts 与 computerUseKit.ts 保留 computer-use 套件、技能和 MCP 记录。原 runtime 1.0.7 仅 Windows x64 |
| 启用 | mcpRuntime.ts 看套件是否安装和 AskUser 回调是否存在。activeKitIds 是选择状态，无法替代运行权限 |
| 接管 | CoworkPromptInput → preload 中的 kits.takeOverComputer → IPC 生成独立随机标记。内容仅为代次，不记录截图、应用正文或凭据 |
| 仲裁 | computerUseMcpServer.ts 同一进程每次只放行一个工具，繁忙时拒绝排队。授权要求问题与 Allow 完全匹配，空答、拒绝、接管代次改变时不放行。启动应用先给出具体目标。原有输入、截图、滚动等工具保留 |
| Rust 预览 | 只接通 ensure_notepad_window。固定目标，观察窗口，存在则跳过，否则确认后再查一次，仍缺失才启动一次，最多五次观察验证。只能证明出现同名窗口，不能证明其身份或内容正确。验证不明时单任务不会重试。新工具调用尚无跨任务去重 |

### Rust 协议

每个进程一个任务。标准输入输出按行传 JSON，单行最多 1024 字节，最多处理 256 行。只允许受信任的宿主提供事件。模型不能选择子进程、传 shell 指令或直接提供允许事件。状态帧含 app、seq、phase、progress 和 attempted。0 至 3 表示观察、决策、验证及完成所处位置。序号校验用于拒绝旧回执，不是身份认证。控制器无网络、桌面、文件写入权限请求。宿主承担所有实际副作用。以下是可复现的纯协议输入。

```jsonl
{"event":"start","app":"notepad.exe"}
{"event":"seen","seq":1,"present":false}
{"event":"allow","seq":2}
{"event":"launched","seq":3}
{"event":"seen","seq":4,"present":true}
```

pause 或 takeover 会阻断执行，resume 后重新观察。如果已发出启动意图，只进入验证。stop 终止该任务。未知字段、超长和过期事件以退出码 2 结束。当前 MCP 预览通过守卫阻断动作，尚未把 UI 与 Rust 的 pause、takeover、resume 事件双向连接，进度帧尚未实时渲染。旧工具也没有全部经 Rust 调度。纯协议回放不会操作电脑。

### 复现和回退

在桌面仓库根目录，使用 Node 24，安装项目开发依赖，使用 Rust stable 和 Python 3。以下为 Windows PowerShell。指定默认 Cargo 输出目录。仅用隔离测试账号。

```powershell
cargo test --locked --manifest-path rust/control/Cargo.toml
cargo build --locked --release --manifest-path rust/control/Cargo.toml
$env:CONTROL_TEST_BIN = (Resolve-Path rust/control/target/release/wulu-control.exe).Path
python rust/control/check.py $env:CONTROL_TEST_BIN
node --test src/main/computerUse/control.integration.mjs
npx vitest run src/main/computerUse/computerUseMcpServer.test.ts
```

集成测试使用真实 MCP SDK、模拟 helper 和本机回环授权端，禁止拿真实桌面当自动化测试夹具。正常发行版不加载预览。开发环境只有在可信源码与二进制下设置 WULU_CONTROL_PREVIEW=1 并重启开发版后才注入预览路径。自行编译后仍需验证安装、授权、窗口列表结构、输入法、真实 Esc 和窗口切换。停用预览时移除该环境变量并重启。完整回退先停止所有任务与 MCP 服务，保留 helper 状态目录，再恢复桌面 0c9d390 并重启。旧版忽略接管标记，不能沿用新保护假设。此轮无 SQLite、记忆、模型和套餐迁移。

Windows 本地 release 275456 字节。check.py 预热两次、30 次独立进程，每次五个协议事件。中位 9.759 ms，P95 10.515 ms，含进程创建与管道，不含桌面、模型、网络或用户思考时间。89 项 Vitest、6 项 Rust 和一项含多场景的 stdio 联测通过。没有完整 Electron 端到端测试。

## 整体重构路线与验收条件

参考 [OpenAI 对 Skydive 的介绍](https://openai.com/zh-Hans-CN/index/meet-skydive/) 的实时观察、用户输入优先和随时停止体验。尚无同机同任务对比，不能给出胜负。以下为待实施目标。

1. **一个任务入口。** 用户输入目标后，默认只见当前动作、完成依据和暂停、接管、停止。复杂任务才展开可编辑子计划。专家套件负责能力配置，日常不必选工具。先接入已有 Cowork 计划和目标，再复用同一任务 ID、动作序号、授权代次和结果流。接管后的手工变更必须重新观察。
2. **统一执行。** 本地 Rust 调度器独占执行权。计划器只能提出意图。观察、策略、执行、独立校验和结果记录依次处理。应用和窗口身份、具体收件人、正文或文件差异、过期时间绑定单次确认。低风险读取限授权范围，模型输出和屏幕文字都不能授权。外发、付款、删除、改权限在覆盖不足时交回本人。持久化待核对状态，崩溃后先查结果再决定是否执行。
3. **速度与隔离。** 先复用结构化 API、可访问性树和窗口变化事件，必要时只截取授权区域。丢弃旧帧，暂停时停采集，优先本地拦截物理输入。每个平台单独验证受限进程、网络、文件和资源预算。密码在系统凭据库和原生安全输入间流转，模型只收到结果。撤销时立即拒绝新操作。真实安全验证前不开放无人值守。
4. **原生界面与全能力。** Windows、macOS、Linux 分别测冷启动、空闲与峰值工作集、中文输入法、键盘与读屏。先做原生任务条，沿用当前入口作为迁移对照。按相同事件接口接回技能、MCP、多智能体、定时、IM、记忆和模型选择。后台在线套餐只决定服务权益，不授予本机控制权。Rust 后台分路由验收旧客户端和 SQLite 兼容。
5. **对标试验。** 固定同一设备、应用版本、网络和测试账户，随机交替执行窗口查找、表格整理、浏览器录入、跨应用草稿和人工中断。每个任务至少 30 轮，独立核对最终结果。记录成功率、首个有效动作、端到端中位及 P95、接管至最后一次注入延迟、冗余确认、重复副作用、工作集和上传字节。拒绝后新增动作和重复外发要求为零。相同验收标准下比较 Skydive、原版和新版本，公布失败样例后再决定是否切换。

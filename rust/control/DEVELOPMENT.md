# 伍陆 Rust 开发地图

这份地图以本分支源码为准。README 按历史阶段记录实验和限制。路径默认从 wulu-superagent 根目录算起，后台路径从 wulu-backend 算起。Windows x64 有桌面预览，其他构建目标目前验证命令行。

## 从哪里改

| 用户动作 | 旧版对照 | Rust 入口和状态 | 边界与回归 |
|---|---|---|---|
| 启动窗口、输入和选择 | src/renderer/components/cowork | rust/control/src/bin/wulu.rs → desktop/gui.rs → desktop/chat.rs，布局在 chat/view.rs，文本渲染在 chat/transcript.rs | 窗口线程持有 Ui，I/O 通过 run 和 tick 传回结果。chat_check.py 使用真实控件和离线模型 |
| 打开或创建旧库副本 | src/main/sqliteStore.ts、libs/dataMigration/dataMigrationService.ts | desktop/audit.rs 校验路径，snapshot.rs 创建副本，snapshot/inventory.rs 检查结构 | 不覆盖已存在目录。snapshot::tests 对照 WAL 源和副本。副本可能含旧凭据 |
| 查找和阅读历史 | src/main/coworkStore.ts 的 searchSessions、countSearchSessions 和消息排序 | archive.rs 提供 Filter、Catalog、Entry、Transcript，chat/browse.rs 负责 UI 请求 | archive/tests.rs、chat_check.py。只读，不运行旧工具 |
| 保存或恢复新对话 | 旧库仅供对照 | chat/shelf.rs，独立 SQLite 和当前用户 DPAPI | shelf_check.py 重启进程。每份最多 20 轮，每账号最多 30 份。无自动保存 |
| 模型、登录、撤销 | src/shared/providers、src/renderer/services/auth.ts | desktop/cloud.rs 管理登录和会话，agent.rs 的 Provider 处理目录和推理 | Windows 凭据库存会话。密码输入不能进入聊天、历史、进度或模型。用户粘入正文的敏感内容不会自动剔除 |
| 计算、暂停、接管 | src/main/computerUse | agent.rs 的 Gate 和 chat，desktop.rs、lib.rs 为任务预览及独立 helper | 仅内置有限整数工具和指定窗口任务。禁止把模型输出交给进程启动接口。window_check.py、agent::tests |
| 高级记忆 | src/main/libs/advancedMemory.ts、memory/memoryEventStore.ts、memory/memoryMigration.ts | rust/memory/src/lib.rs、sidecars.rs，desktop/audit.rs 只展示统计 | rust/memory/tests/compat.rs。事件、来源、信任、墓碑和恢复仍需与旧版逐项对照。没有接管旧版写入和 purge |

表内省略的 Rust 源路径均在 rust/control/src 下，chat/ 在 desktop/ 下。Python 测试在 rust/control。新增数据适配器放在平台无关模块，Win32 代码留在 desktop。新增窗口动作同时更新控件 ID、创建和布局、忙碌状态、消息分发、回归脚本。不要借旧专家套件新增入口。

## 历史读取链路

1. 从「打开历史备份」选择本地、可信、已独立的 SQLite 文件。旧库仍在 WAL 模式时，先退出旧应用，用「创建旧版备份」。仅副本转换为独立日志模式。拒绝操作不会创建副本。
2. Archive 保持只读事务，初始按 main 分组。空白和 NULL 归 main。智能体菜单最多列出 128 项，按标识切换，切换前检查未保存的消息与草稿。这里只切换历史来源，不改变模型身份或启动智能体。
3. 点击「全部」切换仅置顶，「标题」切换正文。输入后按回车或点「搜索」。查询按智能体、置顶和关键词筛选后分页，每页 4 项。旧 read(index) 和 titles 仍保留前 500 项兼容入口，界面用 search 扫描完整标题。标题展示截到 96 字符，检索最长 8192 字节。大小写折叠依 SQLite 内置 lower，仅保证 ASCII。百分号、下划线和反斜线按普通文字匹配。
4. 标题检索打开整段历史，正文检索只显示符合关键词的用户和助手消息。清空关键词再搜索和选择即可查看上下文。消息按 sequence 或 created_at 排序，同值按 created_at 和行号排序。单页最多 100 条或 256 KiB，单条超过 64 KiB 显示占位且不参与正文搜索。用「更早」「较新」翻页，按实际消费的行数移动。返回同一段历史保留草稿和新消息。
5. 当前阅读项由独立 Entry 持有，切换列表页不会把右侧内容错配到新标题。筛选失败保留旧结果。切换历史智能体成功后清理旧上下文。选中文本点击引用只写入草稿，发送仍单独确认。正文扫描是本机线性检索，未建索引，超大库可能较慢。

## 会话目标、用量与分叉

打开任意旧会话后点「目标与分叉」。菜单首项展示目标快照、状态、用量、预算、续行轮数及状态说明。来源和直接分叉按同一智能体隔离，每页 12 个分叉。切换前检查草稿和未保存消息。侧栏保留原查询，关联对话打开完整历史第一页，不沿用正文关键词。

旧版基线为 src/shared/cowork/goal.ts、constants.ts 和 src/main/coworkStore.ts。rust/control/src/archive/context.rs 解析 goal_json，desktop/chat/context.rs 负责菜单和确认。只接受六种已知状态、非空 ID 和目标、有限的创建与更新时间。计数向下取整且不低于零。单条 JSON 上限 64 KiB，目标和状态说明分别截取前 800 个字符。不读取工作树路径、Git 引用或系统提示。缺列和损坏目标分别处理，仍可浏览历史。

只跟随 conversation 和 worktree 两种显式标识，排除自身和重复 ID，不将普通子智能体关系当作分叉。每次只查一层。打开记录不创建分支、切换工作树、调用模型或续跑旧目标。当前未提供在线预算扣费、修改目标或恢复执行。

## 子任务历史

从原会话点「子任务」。左侧按创建时间升序和 ID 排列，每页四项。「只看失败」筛选 error。running 表示制作备份时的状态，不能据此判断任务仍在运行。点击「返回对话」复原原会话、原消息页和草稿。单个任务的说明仅显示前 2048 个字符，名称最多 80 个字符。查看页关闭发送、模型、登录、引用、保存和本机执行入口。

| 入口 | 责任 | 核对方式 |
|---|---|---|
| src/main/subagentRunStore.ts、subagentMessageStore.ts | 旧版运行归属、状态、消息顺序和落盘标识 | 对照 libs/agentEngine/subagent/tracker.ts、sessionMaterializer.ts |
| rust/control/src/archive/runs.rs | runs 按父会话隔离、排除重复运行 ID。run_messages 确定唯一来源，复用 archive.rs 的只读文本投影和分页 | src/archive/tests.rs 覆盖跨父、错键、重复引用、未提交、视图和分页 |
| rust/control/src/desktop/chat/delegation.rs | Panel 独立持有列表、选择项、偏移栈和只读消息。界面线程只应用成功结果 | chat_check.py 通过真实控件检查筛选、来源、草稿和父会话返回 |
| desktop/chat/view.rs、transcript.rs | 隐藏输入框，区分任务输入和子智能体，展示任务来源、说明和历史状态 | 进入面板后不把历史任务加入原会话的 history |

读取顺序如下。

1. 只接受普通表，按运行 ID 精确匹配，messages_persisted 为 1 且存在消息时只读 subagent_messages。即使所有记录都是工具消息，也不转而取另一份正文。
2. 否则核对 child_cowork_session_id、parent_session_id、agent_id、session_key 与 claude_session_id，子会话和反向关联必须唯一。全部符合才从 cowork_messages 读取。
3. 无可靠来源时保留任务信息，标记「无可核验的消息」。不会拼接两份历史，也不会连接网关补齐或重放操作。结构异常时保留前一视图。关联校验只检查一致性，不证明备份可信。
4. 原生预览尚未提供子任务创建、实时调度、重试和取消。归档数据绝不能用作自动执行指令。当前只展示直接子任务。

运行旧版对照测试可用 `npx vitest run src/main/coworkStore.test.ts src/main/libs/agentEngine/subagent/tracker.test.ts src/main/libs/agentEngine/subagent/sessionMaterializer.test.ts`。Rust 与窗口测试命令见下文。

## 后台契约

| 接口 | 后台实现 | 桌面依赖 |
|---|---|---|
| POST /api/auth/login 和 /api/auth/logout | src/routes/auth.js、src/services/nativeSessions.js、src/middleware/auth.js | client 为 wulu-native-v1，使用受限会话。注销本地凭据与撤销远端令牌要分别处理 |
| GET /api/models/available | src/routes/models.js | 校验 accountId，使用服务返回的 modelId，发送前复查。不可把有道来源映射为伍陆官方额度 |
| POST /api/v1/chat/completions | src/routes/model-proxy.js | 上下文最多 6 轮，模型输出按纯文本显示。工具参数需独立核验 |
| GET /api/plans/policy | rust/policy/src/main.rs 和现有 Express 服务 | 后台运行时查 SQLite。套餐和权限不可由本机历史推导。真实支付和线上模型可用性另行验收 |

后台在隔离的临时库运行 `node --test tests/native-session.test.js tests/token-plan.test.js`。Rust 公共套餐旁路服务测试见后台 rust/policy/README.md。后台 SQLite 与桌面 SQLite 分属不同产品，不能互换。

## 迁移检查与未接通模块

运行 `wulu-snapshot inspect WULU.sqlite` 获取 JSON。原有 counts、skillsStatePresent、foreignKeyViolations 保留。inventory.version 为 1。tables 逐表给出 columnsPresent、missingColumns 或 absentOrUnsupported。仅检查允许列表里的必要列，未验证每列业务语义。unmatchedReferences 的数值为非空子键找不到父键的行数，null 表示缺列或缺表，0 表示这项检查没有发现失配。输出不得包含用户正文、数据库路径、配置值或自定义列名。

| 模块 | 表或外部存储 | 旧版入口 | 当前完成度 |
|---|---|---|---|
| 会话 | cowork_sessions、cowork_messages、cowork_session_capsules、cowork_config | src/main/coworkStore.ts | 已支持普通消息、目标和分叉只读导航，摘要、附件与工具回放未迁移 |
| 技能与插件 | kv.skills_state、user_plugins、磁盘目录 | src/main/skills/skillManager.ts | 检查键和表，未执行插件，数据库副本不含磁盘技能目录 |
| MCP | mcp_servers、mcp_launch_resolutions | src/main/libs/mcpBridgeServer.ts | 检查结构和引用，不启动服务器 |
| 智能体 | agents、subagent_runs、subagent_messages | src/main/subagentRunStore.ts、subagentMessageStore.ts | 历史分组、直接子任务、状态、失败筛选与消息查看可用，未调度子智能体 |
| 记忆 | user_memories、user_memory_sources、外部 events.jsonl | src/main/libs/advancedMemory.ts | 检查关系，外部文件需独立备份和只读核对 |
| 即时通信 | im_config、im_session_mappings | src/main/im/imStore.ts | 检查会话关联，不接收或发送消息 |
| 定时 | scheduled_task_meta、scheduled_tasks、scheduled_task_runs | src/main/libs/openclawCronLegacyMigration.ts、libs/dataMigration/dataMigrationService.ts | 仅旧库结构和运行记录关联。缺旧表不能推断没有外部定时任务，不注册或重放 |

检查结果用于定位差异，不自动删除或修复。若发现失配，保留源文件和完整副本，在隔离副本上追查迁移版本、删除策略和外部存储。新增表先同步 snapshot.rs 的 TABLES、inventory.rs 的 SHAPES 和 LINKS，再添加缺列、缺表、无效键与敏感字段反例。

## 验证与回滚

从 rust/control 运行以下命令。Windows 脚本使用合成数据，要求有交互桌面。其他系统执行前四条。性能用例用内存 SQLite 和短合成消息，不代表磁盘冷启动。

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --release --lib benchmark_archive_search -- --nocapture
cargo build --locked --release
python chat_check.py target/release/wulu.exe
python shelf_check.py target/release/wulu.exe
python window_check.py target/release/wulu.exe
```

在桌面仓库根目录安装匹配当前 Node ABI 的 better-sqlite3 后运行 `npx vitest run src/main/coworkStore.test.ts`，对照深页、置顶、字面量和智能体筛选。GitHub 工作流 .github/workflows/memory-shadow.yml 分离 Node 基线与四个平台构建，逐次检查日志和实际产物。

本批没有数据库升级脚本。退出预览，保留原库、独立副本、外部记忆目录和本机加密库，再启动 51a53d9 对应版本可回退目标与分叉导航。回到 3d30fc0 可同时回退子任务查看入口。需要回退源码时仅在该批补丁对应的干净树上先执行 git apply -R --check，再反向应用。不要将测试库、旧凭据或本机加密库提交到仓库。

# WULU 记忆只读对照

基线为 wulu318/wulu-superagent 的 5da8f9ab 与 wulu318/wulu-backend 的 70d1be08。
保留仓库根目录 MIT 许可和 WULU、NetEase Youdao 署名。旧程序仍负责所有写入。
本目录没有接入产品启动、检索、模型、账户、工具执行或后台服务。

## 复现

在本目录使用 Rust stable 和 Node 24。Node 仅供测试。基线模块由 Node 直接加载，测试写入只发生在临时合成工作区。

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
node tests/bench.mjs target/release/wulu-memory
target/release/wulu-memory < /path/to/offline-copy/memory/events.jsonl
```

Windows 在 cmd.exe 中使用下列命令，避免 PowerShell 文本管道转码。

```bat
node tests\bench.mjs target\release\wulu-memory.exe
target\release\wulu-memory.exe < "D:\offline-copy\memory\events.jsonl"
```

程序无路径参数，仅读标准输入。返回 0 表示输入通过本版本解析，空流也算通过，不证明备份完整。
1 表示部分结果，issues 仅列行号和原因。2 表示输入、输出或上限错误。
上限含行尾每行 1 MiB、总计 32 MiB、10 万行。未知版本、字段、枚举、显式 null、
非整数或超出 JS 安全整数的时间戳均须人工核对。旧版宽松接受的缺 id、缺 ts 等输入会被标记。
保留原字节，禁止用摘要或部分重放状态替换原文件。上限不能替代操作系统隔离。

## 对照范围

- tests/oracle.mjs 在隔离目录调用原 readEvents、reduceEvents、summarize、searchMemories、
  ensureMemoryStore、purgeTombstones 及高级记忆文件函数。七组数据逐字段比对记录与统计。
  events 取 readEvents 的长度，与 rebuild 一致。损坏行后的有效事件继续比较，禁用部分结果检索。
- 同毫秒稳定排序，重复 add 和无主更新忽略。保留旧的缺省 trusted、删除时间 0 按未删除统计、
  purge 后 restore 不清除 purged、隔离统计可能包含 purged 等细节。以上只用于兼容性比较。
  records_for_comparison 包含原文和墓碑，禁止记录日志或作为模型输入。后续上线需单独制定安全过滤策略。
- sidecars 只解析调用方提供的相对文件名和文本，核对日记日期与原文、未来消息日期、短 ID 与原始块。
  交付归档不参与检索，缺 ID 不生成随机值。CLI 只读取事件流。未移植关联扩展、Markdown 回写或投递。
- 基准交替启动两个独立进程，预热各两次，再各测 20 次。包含文件读取和进程启动，
  Node 侧包含 TS 加载，不能当作运行中网关、算法或原生 UI 的性能对比。

## 备份与回退

本阶段只使用合成数据。任何真实影子运行前先停止写入，在本地受控存储中按用户、设备与 agent
备份整个工作区（包括 MEMORY.md、memory/、future/delivered）、本地 WULU.sqlite 和后台数据库。
SQLite 使用在线备份 API 或停机一致性快照，不能在 WAL 活跃时单拷主文件。
核对文件清单、哈希、integrity_check、foreign_key_check 与抽样恢复，另建离线副本再输入。
不在原目录运行旧迁移器。出现差异即停止，保留原件。回退时停止 CLI，丢弃测试副本，旧程序继续使用原件。
禁止把备份、测试明文或凭据上传 CI。

## 来源核查

[候选项目 lioensky/VCPToolBox](https://github.com/lioensky/VCPToolBox/tree/8484bc25e2ee1817a6cddab91b94d78e96b3293a)
的 package.json 为 1.0.0，[LICENSE](https://github.com/lioensky/VCPToolBox/blob/8484bc25e2ee1817a6cddab91b94d78e96b3293a/LICENSE)
为 CC BY-NC-SA 4.0。该快照不能证明 WULU 采用了这个版本。两仓库未找到明确版本绑定。
本切片依据 WULU 自身行为实现，未引入 VCP 源码。后续复用前须追溯来源、具体提交、署名与授权范围。

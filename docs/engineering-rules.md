# 工程规则与自动验收

前端本地统一入口：`pnpm verify`。该命令不修改代码、不发版，也不调用真实 Agent CLI。
CI Quality 对每个 PR 和 main 推送运行前端门禁、已有 Bun 契约测试及 Linux/macOS/Windows 的 Rust 检查。

| 约束 | 可执行来源 |
| --- | --- |
| pnpm、锁文件和冻结安装 | package.json preinstall、check:rules、CI frozen-lockfile |
| TypeScript 类型、未使用变量、Vue 类型 | tsconfig.json、vue-tsc（build） |
| 代码风格与 lint | biome.json、lint、format:check |
| Vue script setup / TS、PascalCase 组件、局部样式、显式模板事件 | check:rules |
| Composable 文件名和导出函数名 | check:rules |
| IPC import 边界、既有直接调用不得新增、字面命令注册一致 | check:rules |
| 中文/英文 locale 键和插值对齐、静态模板文案 | check:rules |
| Rust 命令声明与注册列表匹配、四处发布版本一致 | check:rules |
| Agent 协议、群组、恢复与结算离线回放 | test:agents（自动发现 scripts 中全部 *-replay.cjs / *-replay.ts） |
| Agent 驱动策略 | bun test tests/agent-driver-policy.test.ts（CI） |
| 规则自身回归测试 | test:rules |
| 原生格式、静态检查与单元测试 | cargo fmt / clippy / test（3 平台 CI） |

## 规则边界与历史例外

- `scripts/check-project-rules.mjs` 使用 TypeScript 和 Vue SFC 解析器检查前端。IPC 允许 src/api、agent/hub/drivers、agent/tools 的直接协议调用；旧的 store/composable/MCP 调用按文件、命令及出现次数列明。
- 检查静态命令名及当前 Rust 命令声明/注册列表，不替代 Rust 宏编译、动态参数类型或权限验证。历史 Hosts 工具中的未注册字面命令暂列为待偿还的接口债务，并未宣称可正常运行。
- 文案检查范围是 Vue 模板的静态可见文本与常见静态 UI 属性，不是自然语言语义或所有 JS 动态文案；仍需人工检查错误消息、动态表达式、品牌名等。
- `scripts/project-rule-exceptions.json` 只记录引入门禁前的具体存量或必要的非翻译字面量；相同文件新增调用次数也会失败，清除旧问题后要删除对应过期条目。不能用例外绕过新增问题；PR CI 与目标分支基线比较，拒绝新增条目或增加次数（首次引入基线除外）。
- 不应在日常 PR 中扩展基线；若真实存在不可避免的架构/规则例外，单独评审规则及其测试。不要生成全仓库新的基线。
- Biome 仍按现有配置范围运行（包括原有 Vue 扫描限制）；不声称它覆盖所有模板和脚本。
- rustfmt、clippy 与测试在原生环境中执行；实际权限、原生窗口、热键、主题与性能需要单独验收。测试覆盖率不能证明业务语义正确。

## 检查失败时

先读规则输出的文件与具体约束，修复源代码或同步遗漏的注册/翻译，再复跑相应检查。修改规则本身必须提供正反例，仍执行完整 verify。CI 状态只在仓库配置为必需检查后才会阻止合并。

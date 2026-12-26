# Jedi

Jedi 是面向开发者的跨平台 Tauri 2 + Vue 3 桌面工具箱。UI、业务状态和 Agent 调度主要在 `src/`，原生系统操作在 `src-tauri/`。以当前代码和配置为准，不依据旧目录清单推断实现。

## 工作入口

- 开发：`pnpm install --frozen-lockfile` → `pnpm tauri dev`。
- 改完运行 `pnpm verify`。Rust 变更在 `src-tauri/` 运行 `cargo fmt --all --check`、`cargo clippy --locked --all-targets`、`cargo test --locked`。
- 发布走 `pnpm release`，只在明确要求发布时运行。不要手动构造发布标签或提交签名密钥。
- 自动约束及其边界见 [工程规则](docs/engineering-rules.md)；CI 为 `.github/workflows/quality.yml`。不要通过放宽检查、添加历史例外、修改测试期望来让原本错误的行为通过。

## 需要工程判断的规则

- 先定位实际调用链和已有抽象，沿用现有模块边界。修复根因，避免为了清理规范顺手改动无关功能。
- Agent 原生会话、工作目录、权限策略、取消和恢复、持久化以及错误状态必须保持端到端语义一致；修改驱动时添加可离线复现的失败与成功场景。
- 外部进程、系统文件、权限、凭据、网络与用户数据使用最小权限；不要用真实用户数据、生产服务或真实系统修改作为默认测试。
- 涉及窗口、截图、热键、系统权限、主题/布局的变更，说明实机验证范围和未验证的平台。CI 编译通过不是桌面交互验收。

子目录的 AGENTS.md 只补充该模块的语义与风险，不重复根规则。

# OmniCode 手册

OmniCode 是一个面向软件工作的本地优先智能体运行时：事件溯源引擎、终端界面、
浏览器控制面、编辑器协议、SDK，以及基于同一份持久会话的只读可观测工具。

本手册描述当前产品。英文文档是事实来源，中文文档与之对应；功能与状态矩阵见
[`FEATURES.md`](../../FEATURES.md)，排期见 [`ROADMAP.md`](../../ROADMAP.md)。

## 从这里开始

| 页面 | 内容 |
|---|---|
| [快速开始](guides/getting-started.md) | 安装、登录、第一个任务、无头模式、升级。 |
| [会话](guides/sessions.md) | 恢复、分叉、撤销、导出、应用、存储布局。 |
| [交互](guides/interaction.md) | 审批、提问、引导、队列、计划模式、中断。 |
| [记忆](guides/memory.md) | 信任、来源、检索、保存、遗忘、法律保留。 |
| [使用场景](guides/use-cases.md) | 编码、评审、调查与自动化的实用工作流。 |
| [IDE 与 ACP](guides/ides.md) | 通过 Agent Client Protocol 从编辑器驱动 OmniCode。 |
| [Web 与远程控制](guides/web.md) | 启动守护进程、打开 Web UI、安全地暴露。 |
| [远程控制](guides/remote-control.md) | 通过中继配对另一台设备。 |
| [迁移](guides/migration.md) | 从其他智能体导入会话、技能与 MCP 服务器。 |
| [迁移到 V4 认证](guides/migration-v4.md) | 迁移旧版认证配置。 |

## 配置

| 页面 | 内容 |
|---|---|
| [提供商与模型](configuration/providers.md) | 协议类型、托管登录、API Key、自定义注册表、端点规则。 |
| [配置文件](configuration/config-files.md) | `config.toml`、项目覆盖、模型与工具设置。 |
| [环境变量](configuration/env-vars.md) | 运行时变量、目录、凭据、实验开关。 |
| [认证](configuration/authentication.md) | 托管 OAuth、API Key、凭据存储、状态与退出。 |
| [数据位置](configuration/data-locations.md) | 主目录、会话、记忆、日志、索引、缓存。 |
| [覆盖规则](configuration/overrides.md) | 项目与环境配置的层级与优先级。 |

## 参考

| 页面 | 内容 |
|---|---|
| [CLI 参考](reference/omnicode.md) | 命令、参数、退出行为、Web/ACP/导入/导出。 |
| [斜杠命令](reference/slash-commands.md) | 会话内命令及可用条件。 |
| [键盘](reference/keyboard.md) | TUI 快捷键与编辑键。 |
| [工具](reference/tools.md) | 内置工具、审批默认值、参数、平台限制。 |
| [服务器 API](reference/server-api.md) | 守护进程路由与生成的 wire 契约。 |
| [ACP](reference/omnicode-acp.md) | 协议方法、会话、提示、配置、终端桥。 |

## 定制

| 页面 | 内容 |
|---|---|
| [智能体](customization/agents.md) | 配置档案、子智能体、工具白名单、自定义智能体文件。 |
| [技能](customization/skills.md) | 技能根目录、优先级、格式、激活。 |
| [钩子](customization/hooks.md) | 生命周期事件、拦截、失败行为。 |
| [MCP](customization/mcp.md) | 服务器配置、传输、OAuth、授权、私有网络。 |
| [插件](customization/plugins.md) | 市场清单、来源、安装、安全。 |
| [数据源](customization/datasource.md) | 外部数据接缝与来源。 |
| [主题](customization/themes.md) | 主题选择、令牌与自定义主题。 |

## 架构

| 页面 | 内容 |
|---|---|
| [架构](architecture/omnicode-architecture.md) | 包分层、运行时接缝、事件溯源、界面。 |
| [客户端界面](architecture/client-surfaces.md) | CLI、Web、Inspector、可视化、SDK、ACP 边界。 |
| [计算机控制](architecture/computer-control.md) | 屏幕/输入工具、后端、权限、平台限制。 |
| [浏览器控制](architecture/browser-control.md) | 浏览器引用、截图、页面交互。 |
| [目标验证](architecture/goal-verification.md) | 目标状态、续跑、完成检查。 |
| [完成门禁](architecture/completion-gate.md) | 为什么“完成”必须经过验证。 |
| [运行监督](architecture/run-supervisor.md) | 长时间自主工作与恢复。 |
| [移动端清单](architecture/mobile-old-inventory.md) | 历史移动端设计；移动端暂缓。 |
| [插件市场审计](architecture/plugin-marketplace-audit.md) | 市场威胁模型与审计记录。 |

## 质量

| 页面 | 内容 |
|---|---|
| [端到端测试计划](quality/e2e-test-plan.md) | 端到端覆盖与发布检查。 |
| [记忆召回评估](quality/memory-recall-evaluation.md) | 检索预算与评估基线。 |

## 仓库参考

- [功能清单](../../FEATURES.md)
- [路线图](../../ROADMAP.md)
- [智能体与贡献指南](../../AGENTS.md)
- [发布流程](../release.md)
- [API wire 契约](../../packages/API/docs/wire-contract.md)

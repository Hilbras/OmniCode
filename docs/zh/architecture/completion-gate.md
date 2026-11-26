# 完成门禁

> **状态：** 当前 · **最后审阅：** 2026-11-26 · **读者：** 自主运行、目标与审阅流程开发者  
> 英文文档是事实来源。请从[手册索引](../index.md)开始；另见[功能清单](../../../FEATURES.md)与[路线图](../../../ROADMAP.md)。

完成门禁决定是否接受“已完成”的声明。它依赖[目标验证](goal-verification.md)
的判定，而不是模型自述。

## 规则

> 拒绝未经证明的完成，**但仅当目标确实可检查时**。

## 为什么不是一律拒绝

“改进 onboarding 文案”无法由脚本判断好坏。如果严格拒绝所有
`insufficient_evidence`，运行会永远重试同一件事，耗尽预算且无法停止。

| 判定 | 处理 |
|---|---|
| `contradicted` | **拒绝**：记录值违反明确阈值。 |
| `unverified` | **拒绝**：检查执行了但不满足。 |
| `insufficient_evidence` | **允许**：无法机器检查，记录原因但不死锁。 |

放行 `insufficient_evidence` 不是漏洞：它表示目标不可机器验证，诚实做法是允许
完成并记录无法验证的原因。`fromUser`（用户明确确认）高于一切自动检查。

## 拒绝时说什么

拒绝必须带可执行的反馈，指出未满足的标准与原因，例如：

```text
Goal completion was refused: No runtime-observed evidence was recorded for
this goal. Run a verification command (for example the relevant test suite) so
the runtime observes an outcome, then call UpdateGoal again.
```

只说“拒绝”会像死锁一样烧预算。

## 没有显式检查的目标

`buildGoalCriteria` 把没有声明检查的目标转换成一条 `undecidable` 标准，并带上
目标描述。这样每个目标至少有一条标准，门禁保持统一，同时明确“不可自动验证”。

## 状态

完成门禁默认开启；操作者可以为确实无法产生工具观测的目标显式关闭。关闭与放行
都必须记录原因，不能悄悄绕过。

---

**相关：**[手册索引](../index.md) · [功能清单](../../../FEATURES.md) · [路线图](../../../ROADMAP.md) · [仓库](https://github.com/Hilbras/OmniCode)

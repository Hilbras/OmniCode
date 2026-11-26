# 目标验证

> **状态：** 当前 · **最后审阅：** 2026-11-26 · **读者：** 自主运行与目标功能开发者  
> 英文文档是事实来源。请从[手册索引](../index.md)开始；另见[功能清单](../../../FEATURES.md)与[路线图](../../../ROADMAP.md)。

目标验证回答一个问题：**目标是否真的完成，而不是模型说自己完成。**
`verifyGoal` 不采信模型结论，只检查运行时记录的证据。

## 判定

| 判定 | 含义 |
|---|---|
| `verified` | 所有标准与阈值都由记录证据满足。 |
| `unverified` | 检查过，但有标准未满足。 |
| `contradicted` | 运行记录的值落在要求阈值的错误一侧。 |
| `insufficient_evidence` | 无法检查，或没有记录任何证据。 |

只有 `verified` 代表通过。零标准的目标永远不会被验证。

## 证据类型

标准由可执行检查组成，而不是“模型认为”：

```ts
{ kind: 'file_exists', path: 'dist/main.mjs' }
{ kind: 'file_contains', path: 'report.md', pattern: '# done' }
{ kind: 'command_succeeded', command: 'pnpm test' }
{ kind: 'url_contains', url: 'https://…', pattern: 'Order confirmed' }
{ kind: 'fact_at_least', key: 'rows', value: 10 }
{ kind: 'all_of', checks: [...] }
{ kind: 'any_of', checks: [...] }
{ kind: 'not', check: { ... } }
```

证据带时间戳与 `beforeClaim`，完成声明之后才产生的截图不能倒推证明声明。
无法自动判断的标准写成 `{ undecidable: true, reason }`，算作**未证明**，不能算通过。

## 检查如何执行

`createNodeCheckContext` 把标准接到真实机器上：文件的 `stat`/有上限的读取、
带超时的 `/bin/sh -c` 命令、`fetch` URL。结果来自实际发生的事，而不是模型叙述。

## 默认拒绝

`verified` 需要全部标准满足且全部阈值通过。缺少证据的判定都不是通过，因此
未经验证的目标不能被报告为完成。完成门禁如何使用这些判定见
[完成门禁](completion-gate.md)。

---

**相关：**[手册索引](../index.md) · [功能清单](../../../FEATURES.md) · [路线图](../../../ROADMAP.md) · [仓库](https://github.com/Hilbras/OmniCode)

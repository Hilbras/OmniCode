# 监督自主运行

> **状态：** 当前 · **最后审阅：** 2026-11-26 · **读者：** 自主运行与计算机控制开发者  
> 英文文档是事实来源。请从[手册索引](../index.md)开始；另见[功能清单](../../../FEATURES.md)与[路线图](../../../ROADMAP.md)。

长时间自主运行需要一层“下一步该做什么”的决策。`decideNext` 是纯函数：不依赖
浏览器、显示器或模型，因此规则可以在毫秒级测试中完全覆盖。

## 决策

```ts
type SupervisorDecision =
  | 'continue' | 'goal_complete' | 'goal_blocked'
  | 'stop_max_actions' | 'stop_deadline' | 'stop_budget' | 'stop_loop';
```

检查顺序是语义的一部分：

1. 已完成 → `goal_complete`
2. 被阻塞 → `goal_blocked`
3. 超过截止时间 → `stop_deadline`
4. 预算耗尽 → `stop_budget`
5. 操作数上限 → `stop_max_actions`
6. 同一动作失败超过重试上限 → `stop_loop`
7. 否则 → `continue`

**限制检查先于成功报告。** “因为截止时间到了而停止”和“完成任务”是两种不同结果，
不能合并；测试固定了二者的区分。

## 两种循环检测

- 单轮步数上限：`loop_control.max_steps_per_turn`，防止一轮内无限步进。
- 跨轮动作指纹：`LoopDetector` 按动作与参数指纹计数，`decideNext` 在失败超过
  `maxRetries` 时停止。两者互补，缺一不可。

## 重试策略

只重试 `transient`、`network`、`tool` 三类；认证错误、非法动作、应用错误、
模型错误和未知错误不重试。`backoffDelayMs` 指数增长并封顶 30 秒。

失败按**动作指纹**计数，而不是全局计数：三个不同的瞬时失败是噪声，同一个动作
连续失败三次说明方法不对，应重新规划。成功会清除该指纹的计数。

## 动作日志

`actionLog.ts` 以 JSON Lines 记录每次动作：时间、动作、参数、耗时、成功与否、
失败类别，以及操作后截图引用。日志用于恢复、审计和复现，不记录秘密。

---

**相关：**[手册索引](../index.md) · [功能清单](../../../FEATURES.md) · [路线图](../../../ROADMAP.md) · [仓库](https://github.com/Hilbras/OmniCode)

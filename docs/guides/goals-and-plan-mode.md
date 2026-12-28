---
title: Goals & plan mode
description: Autonomous goal lifecycle, budgets, plan mode and plan approval.
---

# Goals & plan mode

## Goals

A goal is a durable, verifiable objective the agent works toward across turns. Goals are recorded
as `goal_set` / `goal_updated` events and survive resume.

### Tools

| Tool | Purpose |
| --- | --- |
| `CreateGoal` | Create a goal with an objective and optional completion criterion |
| `GetGoal` | Read the current goal (`null` when none) |
| `UpdateGoal` | Mark active, complete or blocked with a reason |
| `SetGoalBudget` | Set limits: turns, tokens, milliseconds, seconds, minutes or hours |

### Lifecycle

Statuses: `active`, `paused`, `blocked`, `complete`, `cancelled`. A goal needs a checkable end
state. `CreateGoal` fails when a live goal exists unless `replace: true` is passed. Budgets are
enforced and reported; stagnation is tracked over consecutive turns.

### Slash commands

`/goal <objective>` starts a goal. `/goal status|pause|resume|cancel|replace|next` manages it;
`/goal next` queues follow-up work while the current goal keeps running.

### SDK

`SessionHandle` exposes `goal()`, `create_goal(...)`, `pause_goal`, `resume_goal`, `block_goal`,
`cancel_goal`, `set_goal_budget`, `clear_goal`.

## Plan mode

Plan mode is a read-only planning phase. It blocks workspace writes except the session plan file
and guides the model through explore → design → review → write plan → exit.

- Toggle with `Shift+Tab` or `/plan [on|off|clear]`.
- Start a session in plan mode with `[permissions].default_plan_mode = true`.
- The plan file lives at
  `<home>/sessions/<id>/agents/main/plans/plan.md`.
- `EnterPlanMode` enters plan mode; `ExitPlanMode` presents the plan for approval. When multiple
  approaches exist, `ExitPlanMode` can include options for the user to choose.

While plan mode is active, write tools are refused with an explicit message and shell commands
follow normal permission rules.

---
status: concluded
applies_to:
  - src/main_loop.rs
  - src/interface.rs
  - src/schedule
  - src/stack
  - src/api.rs
---

# B3：改动清单与依赖

> 本文把 B1/B2 的差异整理成可实施的分组，只说明“改什么、依赖什么、能否单独验证”，不规定 C 阶段的切片顺序和完成标准；切片由 C 阶段按本文依赖生成。

## 问题与方法

**问题**：B1/B2 得到的是逐条差异和接口变更，直接逐条改会把调度循环拆成无法编译的中间态。需要按“可独立编译/验证”的边界分组，并标出必须先做的依赖。

**方法**：

- 以“一个分组改完后，代码仍能编译，且至少有场景可走查”为粒度。
- 分组不按文件划分：同一分组可以跨 `interface.rs`、`main_loop.rs`、`schedule/`、`stack/`。
- 依赖只记录“代码上必须先后”的关系；设计缺口（G0）单独列出，不算代码分组。

## 分组总表

| 组 | 内容 | 主要代码锚点 | 前置 | 可并行 | 独立编译/验证 | 外部接口评审 |
|---|---|---|---|---|---|---|
| G0 | 设计已收束：Q-019、Q-058–Q-067、Q-069–Q-075、Q-077–Q-078 全部关闭，A 阶段 design 标 `decided`；合入的 task-model 是补充材料，不属于 C 前置；Q-076（状态/action 无锁路径）仍 open | `design/`、`questions.md` | — | — | 不涉及代码 | 无 |
| G1 | `Irq` interface 与共享代码替换 | [interface.rs:72](../../../src/interface.rs#L72)、[api.rs:436](../../../src/api.rs#L436)、[main_loop.rs:787](../../../src/main_loop.rs#L787)、[trap_wait_queue.rs:117](../../../src/schedule/trap_wait_queue.rs#L117) | G0 | 与 G4 可并行（G4 先用现有 IRQ，G1 后替换） | 可编译；用户态 no-op / 内核态嵌套 restore 可走查 | I-01/I-02/I-04 |
| G2 | `Task`/`TrapInfo` 接口基线：`usize` IRQ state、删除 `Blocking`、`context_type` 取代 `is_coroutine`、`restore_*` 拆分、`set_wake_data`、`from_task`（K 不特殊）；`state`/`set_state`/`set_action` 统一受状态锁保护（Q-076）；新增 `current_task_waker`/`park_current`（Q-077）；`handle(task, is_shadow)` 与 `complete_trap(task, is_shadow)`（Q-078）；`new_handler` 删除与 `register_trap_handler` 新增在 G7 完成，以保持 C2 到 C7 可运行 | [interface.rs:226](../../../src/interface.rs#L226)、[interface.rs:129](../../../src/interface.rs#L129)、[block_queue.rs:313](../../../src/block_and_wake/block_queue.rs#L313) | G1 | 与 G3 可并行 | 只改接口会破坏 OS 适配；需与 OS 桩一起编译，不能独立运行 | T-02/T-03/T-07/T-08/T-09/T-10/R-01/R-07 |
| G3 | 删除事件源 `sources` 数组；`Scheduler` 保留 `ReadyQueue`；per-CPU `TrapWaitQueue` 移到内核私有状态；`ReadyQueue` 去 vtable | [scheduler.rs:52](../../../src/schedule/scheduler.rs#L52)、[scheduler.rs:102](../../../src/schedule/scheduler.rs#L102)、[event_source.rs:119](../../../src/schedule/event_source.rs#L119)、[ready_queue.rs:69](../../../src/schedule/ready_queue.rs#L69) | G1 | 与 G2 可并行 | 可编译；基本调度/就绪队列可走查；trap 队列保留 | 无 OS 签名变化；`user_init` 受影响 |
| G4 | 全部栈池 per-CPU 同步；删除 `set_current_stack` 的跨 CPU 检查；删除 VVAR 中的 `KERNEL_SCHEDULER`/`KERNEL_STACKS`，改为内核私有数据；保留调度模块对用户态 `StackHandler` 的访问 | [current.rs:126](../../../src/current.rs#L126)、[stack/handler.rs:92](../../../src/stack/handler.rs#L92)、[api.rs:414](../../../src/api.rs#L414)、[main_loop.rs:69](../../../src/main_loop.rs#L69) | G0 | 与 G1 可并行 | 可编译；线程/协程/多核栈切换可走查 | S-01/S-03/S-04/S-05（结构，非 OS 签名） |
| G5 | 接收队列：VVAR 布局、`ReceiveQueue`、新的跨进程唤醒接口、`Task::set_wake_data`；`wake`/`wake_task` 语义限制为同进程/内核任务 | [block_queue.rs:288](../../../src/block_and_wake/block_queue.rs#L288)、[current.rs:24](../../../src/current.rs#L24)、[cross-process-wake.md](../../design/cross-process-wake.md) | G2、G3 | 与 G6 可并行 | 需要合成生产者/消费者场景；仓库内无自动测试 | T-03、E-07/E-08 |
| G6 | 影子任务 K：OS 创建 per-CPU K 并 `register_shadow_task()`、`current_shadow_task()`、用户态发生的内核态 trap 入口、`run_shadow_task`、K 的地址空间切换、跨核完成由时钟中断唤醒（Q-066/Q-072） | [main_loop.rs:54](../../../src/main_loop.rs#L54)、[main_loop.rs:368](../../../src/main_loop.rs#L368)、[kernel-shadow-task.md](../../design/kernel-shadow-task.md) | G1、G2、G3 | 与 G5 可并行 | 用户 trap 场景可走查；OS trap 入口通过 `current_shadow_task()` 保存到 K | R-01/R-05、C-01 |
| G7 | trap 队列/handler 重写：handler 循环取 TrapInfo；调用 `TrapInfo::handle` 并按 0/1/-1 决定唤醒责任；耗时/阻塞/跨 vspace 三种情况创建子服务任务；子服务任务不访问队列、可阻塞/中断，但不切 vspace，属于目标 vspace；可以从一个 vspace 中创建属于另一个 vspace 的子服务任务 | [trap_wait_queue.rs:39](../../../src/schedule/trap_wait_queue.rs#L39)、[trap_wait_queue.rs:114](../../../src/schedule/trap_wait_queue.rs#L114)、[trap.md](../../design/trap.md) | G3、G6 | 与 G5 的 OS 侧可并行 | handler 队列空/非空、子服务任务、跨 vspace 可走查 | R-03/R-06、E-04/E-05 |
| G8 | `kschedule`/`uschedule` 重构 + 优先级合并 + `Context`/汇编：任务只从就绪队列取；从 `kschedule` 进入也走 `uschedule` 第 1 步搬运（Q-067）；`into_user` 进入 `uschedule`；删除 `into_user_context`/`utok_schedule`/`krun_utask` | [main_loop.rs:391](../../../src/main_loop.rs#L391)、[main_loop.rs:555](../../../src/main_loop.rs#L555)、[main_loop.rs:623](../../../src/main_loop.rs#L623)、[arch/riscv.rs:294](../../../src/arch/riscv.rs#L294) | G2、G3、G4、G5、G6、G7 | 与 G9/G10 不可并行（它们依赖 G8） | 单核/多核调度、K 恢复、用户/内核切换可走查 | C-01/C-02/C-03、P-01–P-04 |
| G9 | 删除 `SCHEDULER_WAIT_CONTEXT`；OS 使用 `api::idle_entry()` 创建并 `register_idle_task` 登记 per-CPU idle，调度器保存并管理选择；就绪/接收队列都空时选 idle；trap_entry 对 K/idle 的 Ready 跳过就绪队列 | [main_loop.rs:438](../../../src/main_loop.rs#L438)、[current.rs:31](../../../src/current.rs#L31)、[api.rs:50](../../../src/api.rs#L50) | G8 | 无 | 无任务/WFI/时钟中断唤醒、K/idle 不入队可走查 | N-01/N-06 |
| G10 | 初始化/进程生命周期：K、handler、栈池、接收队列、`process_drop` 约定；删除 `KERNEL_SCHEDULER`/`KERNEL_STACKS` 的 VVAR 槽 | [api.rs:41](../../../src/api.rs#L41)、[api.rs:153](../../../src/api.rs#L153)、[api.rs:185](../../../src/api.rs#L185) | G1–G9 | 最后 | 初始化顺序/重复初始化/销毁可走查 | N-01–N-06 |

> C3–C6 是中间态：不依赖 OS handler 测例；`new_handler` 可为空实现/占位，trap 端到端处理在 G7/C7 恢复（Q-073）。

## 依赖关系

```text
G0 设计已收束
 ├─> G1 Irq ──> G2 Task/TrapInfo ──> G3 事件源删除 ──> G5 接收队列
 │                                      └────────────> G6 影子任务 ──> G7 trap handler
 ├─> G4 栈池（与 G1 并行）                                                  │
 │                                                                         v
 └──────────────────────────────────────────────────────────> G8 调度循环/Context
                                                                  └─> G9 idle ──> G10 初始化
```

关键路径：`G0 → G1 → G2 → G3 → G6 → G7 → G8 → G9 → G10`。G4 与 G1 并行，但必须在 G8 前完成；G5 与 G6 并行；G2 与 G3 并行。

## 可并行的批次

| 批次 | 可同时进行 | 说明 |
|---|---|---|
| 1 | G1、G4 | G1 改 IRQ，G4 改栈锁；G4 的 IRQ 替换可放到 G1 后。 |
| 2 | G2、G3 | G2 改接口，G3 删事件源；都依赖 G1，互不依赖。 |
| 3 | G5、G6 | 接收队列与影子任务都依赖 G2/G3；改通信/唤醒 vs trap/调度入口，冲突面小。 |
| 4 | G7 | 依赖 G3/G6；handler 与子服务任务的重写。 |
| 5 | G8 | 汇合 G2/G3/G4/G5/G6/G7；调度循环与 `Context`/汇编一起改，避免“kschedule 已进 into_user、into_user 还没进 uschedule”的中间态。 |
| 6 | G9 | G9 依赖 G8（idle 登记与选择）。G10 收尾依赖 G9，不能与 G9 并行。 |

## 独立编译/验证边界

| 组 | 能否单独编译 | 能否单独运行/走查 | 不能单独的原因 |
|---|---|---|---|
| G1 | 能 | 能（IRQ no-op/restore 场景） | 完整调度仍需 G2 之后 |
| G2 | 能，但 OS 适配会断 | 不能 | `Task`/`TrapInfo` 签名变化需要 OS 实现同步 |
| G3 | 能 | 能（基本就绪队列调度） | trap 队列保留，handler 仍走旧路径直到 G7 |
| G4 | 能 | 能（栈池/多核切换） | 完整验证需要 G1 的 IRQ 替换 |
| G5 | 能 | 需要合成生产者/消费者 | 仓库内无自动测试；依赖 G2 的唤醒数据接口 |
| G6 | 能 | 能（K 保存/入口走查；不要求 handler 处理） | 需要 OS 创建/登记 K，并通过 `current_shadow_task()` 取得 K |
| G7 | 能 | 能（handler/子服务任务/跨 vspace） | 依赖 G6 的 `is_shadow` 与 K 路径 |
| G8 | 能 | 能（单核/多核调度、K 恢复、用户/内核切换） | 依赖 G2/G3/G4/G5/G6/G7；与 `Context`/汇编一起改 |
| G9 | 能 | 能（空闲/WFI/timer 唤醒、K/idle 不入队） | 依赖 G8；idle 由 OS 创建并登记 |
| G10 | 能 | 能（初始化/销毁场景） | 依赖全部前置 |

## 顺序风险（不建议的顺序）

| 顺序 | 风险 |
|---|---|
| 先 G6 后 G5 | 用户 trap 入口已接 K，但接收队列尚未定义；trap 处理与唤醒路径混用旧/新语义。 |
| 先 G7 后 G6 | handler 拿不到 `is_shadow`，只能保留旧 `TrapItem`，G6 再改一次队列结构。 |
| 先 G5 后 G2 | 唤醒数据接口未定，`ReceiveQueue` 条目和 `Task` 写入方法会反复改。 |
| 先 G8 后 G7 | `uschedule` 搬运接收队列时 handler 还未按目标设计唤醒，调度路径会混用两套 trap 语义。 |
| 先 G9 后 G8 | 删除等待上下文后，若 OS 尚未提供 idle 任务，无任务时会直接掉出调度循环。 |
| 把 G8 拆成“先改 kschedule 进 into_user，再改 into_user 进 uschedule” | 中间态会调用一个仍进入 `run_task` 的 `into_user`，用户调度器不会被执行；`Context`/汇编必须与 `kschedule`/`uschedule` 同组或作为其前置契约。 |

## 必须单独评审的外部接口

| 组 | 接口 | 需要确认 |
|---|---|---|
| G1 | `Irq` vtable 初始化 | 内核/用户各自的初始化点；用户态 no-op 是否真的不需要保存状态。 |
| G2/G7 | `Task::context_type`/`restore_*`/`set_wake_data`、`TrapInfo::from_task`；`new_handler` 删除/`register_trap_handler` 新增在 G7 | `context_type` 取代 `is_coroutine`；`restore_*` 拆分；`from_task(K)` 不特殊；`new_handler` 删除/`register_trap_handler` 新增在 G7 完成。 |
| G5 | 新的跨进程唤醒/接收队列接口 | 与 `wake`/`wake_task` 的边界；满时返回失败的错误码。 |
| G8 | `Context::into_user`、`into_user_context` | `into_user` 进入 `uschedule`；删除 `into_user_context` 及旧汇编入口。 |
| G10 | `kernel_init_*`/`process_init`/`user_init`/`process_drop` | 新增初始化职责和销毁约定。 |

## 结论

- 依赖现在满足“仅有大序号依赖小序号”：G2/G3 依赖 G1；G5/G6 依赖 G2/G3；G7 依赖 G3/G6；G8 依赖 G2–G7；G9 依赖 G8；G10 依赖 G1–G9。
- 旧版把调度循环与 `Context` 拆成两个组（旧 G6/G10），会出现“kschedule 已进入 `into_user`、`into_user` 仍进入 `run_task`”的中间态；现在合并为 G8，`kschedule`/`uschedule`、`into_user` 语义、旧入口删除同组完成。
- G2 的 `from_task(K)` 不特殊：K 是 trap 上下文的内核态任务，与内核态被 trap 的任务同类。
- G3/G7 保留 `TrapWaitQueue`；删除事件源 `sources` 不等于删除 trap 队列。
- G4 删除跨 CPU 栈使用检查，因为 per-CPU 栈池 + 每 CPU 独立同步已经解决它要排查的历史问题。
- G9 的 idle 由 OS 使用 `api::idle_entry()` 创建并通过 `register_idle_task` 登记，调度器只管理选择；`trap_entry` 的 Ready 例外从“K”扩展为“K 或 idle”。
- G8 中 `wake`/`wake_task` 不改签名，只限制语义；跨进程走 G5 的新接口。

## 相关文档

- [B1：路径映射](b1-path-mapping.md)
- [B2：接口变更表](b2-interface-changes.md)
- [B4：验证方案](b4-validation.md)
- [0003 计划](../../plans/0003-scheduler-refactor/README.md)

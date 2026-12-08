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
| G0 | 确认 B 发现的剩余设计缺口（仅 Q-064）；其余 Q-058–Q-063、Q-065 已关闭，design 已标 `decided` | `design/`、`questions.md` | — | 与 G1 的部分内部准备可并行 | 不涉及代码 | 需要确认 Q-064 |
| G1 | `Irq` interface 与共享代码替换 | [interface.rs:72](../../../src/interface.rs#L72)、[api.rs:436](../../../src/api.rs#L436)、[main_loop.rs:787](../../../src/main_loop.rs#L787)、[trap_wait_queue.rs:117](../../../src/schedule/trap_wait_queue.rs#L117) | G0 的 I-01/I-02 已确认 | 与 G8 可并行（G8 先用现有 IRQ，G1 后替换） | 可编译；用户态 no-op / 内核态嵌套 restore 可走查 | I-01/I-02/I-04 |
| G2 | `Task`/`TrapInfo` 接口基线：`usize` IRQ state、删除 `Blocking`、唤醒数据、`from_task(K)`、`new_handler` 语义 | [interface.rs:226](../../../src/interface.rs#L226)、[interface.rs:129](../../../src/interface.rs#L129)、[block_queue.rs:313](../../../src/block_and_wake/block_queue.rs#L313) | G0 的 T-02/T-03/R-01/R-03 已确认；G1 | 与 G3 可并行 | 只改接口会破坏 OS 适配；需与 OS 桩一起编译，不能独立运行 | T-02/T-03/R-01/R-03 |
| G3 | 删除事件源；`Scheduler` 只保留就绪队列；`ReadyQueue` 去 vtable | [scheduler.rs:52](../../../src/schedule/scheduler.rs#L52)、[scheduler.rs:102](../../../src/schedule/scheduler.rs#L102)、[event_source.rs:119](../../../src/schedule/event_source.rs#L119)、[ready_queue.rs:69](../../../src/schedule/ready_queue.rs#L69) | G0 的 E-01–E-03 已确认 | 与 G2 可并行 | 可编译；基本调度/就绪队列可走查；trap 队列需临时直连 | 无 OS 签名变化；`user_init` 受影响 |
| G4 | 影子任务 K：per-CPU K、`current_shadow_task()`、用户 trap 入口、`run_shadow_task`、`kschedule` 的 K 分支 | [main_loop.rs:54](../../../src/main_loop.rs#L54)、[main_loop.rs:368](../../../src/main_loop.rs#L368)、[kernel-shadow-task.md:52](../../design/kernel-shadow-task.md) | G1、G2、G3；Q-058/Q-059 已关闭 | 与 G7 可并行 | 用户 trap 场景可走查；OS trap 入口通过 `current_shadow_task()` 保存到 K | R-01/R-05、C-01 |
| G5 | trap 队列/handler 重写：per-CPU 队列、`is_shadow`、预创建 handler、不切 vspace、跨 vspace 复用同一 handler | [trap_wait_queue.rs:39](../../../src/schedule/trap_wait_queue.rs#L39)、[trap_wait_queue.rs:114](../../../src/schedule/trap_wait_queue.rs#L114)、[trap.md:34](../../design/trap.md) | G4；Q-061 已关闭 | 与 G10 的 OS 侧可并行 | handler 队列空/非空、同 vspace/跨 vspace 可走查 | R-03、E-04/E-05 |
| G6 | `kschedule`/`uschedule` 重构：接收队列搬运、进程/任务优先级、进入 `into_user` | [main_loop.rs:391](../../../src/main_loop.rs#L391)、[main_loop.rs:555](../../../src/main_loop.rs#L555)、[main_loop.rs:623](../../../src/main_loop.rs#L623)、[scheduling-loop/design.md:126](../../design/scheduling-loop/design.md) | G3、G4、G5、G7 | 与 G10 的 OS 侧可并行 | 单核/多核调度可走查；依赖接收队列 | C-01/C-03、P-01–P-04 |
| G7 | 接收队列与唤醒数据：VVAR 布局、`ReceiveQueue`、`wake_task` 数据、`Task` 写 TCB | [block_queue.rs:288](../../../src/block_and_wake/block_queue.rs#L288)、[current.rs:24](../../../src/current.rs#L24)、[cross-process-wake.md:41](../../design/cross-process-wake.md) | G2、G3；Q-060/Q-062/Q-065 已关闭 | 与 G4 可并行 | 需要合成生产者/消费者场景；仓库内无自动测试 | T-03、E-07/E-08 |
| G8 | 用户栈池 per-CPU 同步 | [current.rs:126](../../../src/current.rs#L126)、[stack/handler.rs:92](../../../src/stack/handler.rs#L92)、[api.rs:414](../../../src/api.rs#L414) | G0 的 S-01 方向已确认 | 与 G1 可并行 | 可编译；线程/协程/多核栈切换可走查 | S-01（结构，非 OS 签名） |
| G9 | 删除 `SCHEDULER_WAIT_CONTEXT`；idle 由 OS 实现，调度器不管理 | [main_loop.rs:438](../../../src/main_loop.rs#L438)、[current.rs:31](../../../src/current.rs#L31)、[api.rs:50](../../../src/api.rs#L50) | G6；Q-063 已关闭 | 与 G11 可并行 | 无任务/WFI/时钟中断唤醒可走查 | N-01 |
| G10 | `Context`/汇编/OS 约定：`into_user` 进 `uschedule`、处理 `into_user_context`（Q-064：倾向保留给 K）、删除 `utok_schedule`/`krun_utask` | [interface.rs:104](../../../src/interface.rs#L104)、[main_loop.rs:415](../../../src/main_loop.rs#L415)、[main_loop.rs:731](../../../src/main_loop.rs#L731)、[arch/riscv.rs:294](../../../src/arch/riscv.rs#L294) | G4、G6；G0 的 Q-064 | OS 侧改动与 G5/G6 可并行 | 需要与 OS 一起编译；汇编标签/返回值需逐条核对 | C-01/C-02/C-03 |
| G11 | 初始化/进程生命周期：K、handler、栈池、接收队列、`process_drop` 约定 | [api.rs:41](../../../src/api.rs#L41)、[api.rs:153](../../../src/api.rs#L153)、[api.rs:185](../../../src/api.rs#L185) | G1–G10 | 最后 | 初始化顺序/重复初始化/销毁可走查 | N-01–N-05 |

## 依赖关系

```text
G0 剩余设计缺口
 ├─> G1 Irq
 │    ├─> G2 Task/TrapInfo 基线 ──> G4 影子任务 ──> G5 trap handler ──┐
 │    └─> G8 栈池（可先用现有 IRQ，再随 G1 替换）                      │
 ├─> G3 事件源删除 ──> G4 / G5 / G6 / G7                              │
 ├─> G7 接收队列（依赖 G2、G3）──────────────────────────────────────┤
 └─> G10 Context/汇编（依赖 G4、G6）                                  │
                                                                      v
                                                    G6 kschedule/uschedule 重构
                                                      ├─> G9 idle 任务
                                                      └─> G11 初始化收尾
```

关键路径：`G0 → G1 → G2 → G4 → G5 → G6 → G11`。G3 和 G7 是与 G4 并行的两条输入；G8 是旁路；G10 的 OS 侧改动可以早做，但共享代码的切换要等 G4/G6。

## 可并行的批次

| 批次 | 可同时进行 | 说明 |
|---|---|---|
| 1 | G1、G8 | 两者都涉及“共享代码取 per-CPU 资源”，但分别改 IRQ 和栈锁；先做哪个都不会阻塞对方。 |
| 2 | G2、G3 | G2 改接口，G3 删事件源；都依赖 G1，但互不依赖。G2 会破坏 OS 适配，适合与 OS 侧桩同步做。 |
| 3 | G4、G7 | 影子任务和接收队列都依赖 G2/G3；G4 主要改 trap/调度入口，G7 主要改通信/唤醒，冲突面小。 |
| 4 | G5、G10（OS 侧） | G5 改 handler，G10 改 `Context`/汇编；G10 的共享代码部分要等 G6。 |
| 5 | G6 | 汇合 G3/G4/G5/G7；不建议再与其它大组并行，否则调度循环会出现多个中间态。 |
| 6 | G9、G11 | G9 依赖 G6；G11 是收尾，二者可并行但都要在 G6 之后。 |

## 独立编译/验证边界

| 组 | 能否单独编译 | 能否单独运行/走查 | 不能单独的原因 |
|---|---|---|---|
| G1 | 能 | 能（IRQ no-op/restore 场景） | 完整调度仍需 G2 之后 |
| G2 | 能，但 OS 适配会断 | 不能 | `Task`/`TrapInfo` 签名变化需要 OS 实现同步 |
| G3 | 能 | 能（基本就绪队列调度） | trap 队列需要临时直连，否则 handler 无法唤醒 |
| G4 | 能 | 能（用户 trap 场景） | 需要 OS trap 入口通过 `current_shadow_task()` 取得 K |
| G5 | 能 | 能（handler 队列/跨 vspace 场景） | 依赖 G4 的 `is_shadow` |
| G6 | 能 | 能（单核/多核调度场景） | 依赖 G3/G4/G5/G7 |
| G7 | 能 | 需要合成生产者/消费者 | 仓库内无自动测试；依赖 G2 的唤醒数据接口 |
| G8 | 能 | 能（栈池/多核切换） | 完整验证需要 G1 的 IRQ 替换 |
| G9 | 能 | 能（空闲/WFI/timer 唤醒） | 依赖 G6 |
| G10 | 共享代码能，OS 侧不能单独 | 需要与 OS 一起 | `Context` 是 OS 实现的 trait |
| G11 | 能 | 能（初始化/销毁场景） | 依赖全部前置 |

## 顺序风险（不建议的顺序）

| 顺序 | 风险 |
|---|---|
| 先 G4 后 G3 | `kschedule` 还在事件源框架里加 K 分支，G3 删除事件源时又要重写一次；可以编译但返工大。 |
| 先 G5 后 G4 | handler 拿不到 `is_shadow`，只能先保留旧 `TrapItem`，G4 再改一次队列结构。 |
| 先 G7 后 G2 | 唤醒数据接口未定，`ReceiveQueue` 条目和 `Task` 写入方法会反复改。 |
| 先 G6 后 G5 | `uschedule` 搬运接收队列时 handler 还未按目标设计唤醒，调度路径会混用两套 trap 语义。 |
| 先 G10 后 G6 | `into_user` 进入 `uschedule` 后，`uschedule` 还没有接收队列/优先级逻辑，用户调度器会跑不完整。 |
| 先 G9 后 G6 | 删除等待上下文后，若 OS 尚未提供 idle 任务，无任务时会直接掉出调度循环。 |

## 必须单独评审的外部接口

| 组 | 接口 | 需要确认 |
|---|---|---|
| G1 | `Irq` vtable 初始化 | 内核/用户各自的初始化点；用户态 no-op 是否真的不需要保存状态。 |
| G2 | `Task::set/get_irq_state`、`TaskState::Blocking`、唤醒数据、`TrapInfo::from_task/new_handler` | 签名和语义；OS 实现改动量。 |
| G7 | `wake`/`wake_task` | 是否给 `wake_task` 加 `data` 参数；是否保留旧签名；跨进程/本进程是否同一路径。 |
| G10 | `Context::into_user`、`into_user_context` | `into_user` 语义变更；`into_user_context` 保留/删除待 Q-064；OS 汇编入口适配。 |
| G11 | `kernel_init_*`/`process_init`/`user_init`/`process_drop` | 新增初始化职责和销毁约定。 |

## 结论

- 依赖的主干是“IRQ → 接口基线 → 影子任务 → handler → 调度循环 → 初始化”；事件源删除和接收队列是两条可并行的输入，但都必须在调度循环重构前完成。
- 最容易被低估的是 G10：`into_user` 只改语义不改签名，但 OS 汇编入口不改就无法进入 `uschedule` 第 1 步；它应该与 G4/G6 一起排，而不是留到最后。
- G8 可以早做，但 `StackHandler::set_current_stack` 的跨 CPU 检查在 per-CPU 锁下需要重新设计，不能只把一把锁拆成多把锁。
- G0 不是形式步骤：Q-064 不确认，G10 的实现只能靠临时假设，后续会返工；其余 Q 已关闭。

## 相关文档

- [B1：路径映射](b1-path-mapping.md)
- [B2：接口变更表](b2-interface-changes.md)
- [B4：验证方案](b4-validation.md)
- [0003 计划](../../plans/0003-scheduler-refactor/README.md)

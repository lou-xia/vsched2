---
status: concluded
applies_to:
  - src/main_loop.rs
  - src/arch/riscv.rs
  - src/interface.rs
  - src/schedule
  - src/stack
---

# B1：调度路径映射

> 基线：tag `stage-a-design-closed`（commit `5a8c4f4`）。本文把 A 阶段设计中的入口/出口逐条映射到现行代码，只记录差异，不给出实施步骤；接口细节见 [B2](b2-interface-changes.md)，改动分组见 [B3](b3-change-inventory.md)，验证见 [B4](b4-validation.md)。
>
> 2026-12-08 更新：Q-058–Q-067、Q-069–Q-071 已全部关闭；Q-059 的设计修改在 commit `841d97a`，相关路径已按新设计更新。

## 问题与方法

**问题**：A 阶段的 `design/` 已按影子任务、接收队列和 IRQ 接口重写，但代码仍是 D-001/事件源方案。需要确认每条设计路径在代码中的对应位置、缺失程度和接口影响，作为 C 阶段切片的输入。

**方法**：

- 以 `src/main_loop.rs` 的入口/出口为骨架，逐条对照 `design/scheduling-loop/design.md`、`design/trap.md`、`design/kernel-shadow-task.md`、`design/irq-interface.md`、`design/communication.md`。
- 只记录“代码点是否存在、语义是否一致、顺序是否一致”；设计本身的缺口单列在文末，并登记为 Q。
- 代码锚点使用当前文件行号；同一函数只列关键锚点，不逐行抄代码。

**状态图例**：

- `已对齐`：现行实现与目标设计在职责和顺序上一致，只差命名/细节。
- `部分对齐`：主体存在，但缺少目标设计的字段、分支或同步语义。
- `缺失`：现行代码没有对应路径。
- `冲突`：现行实现与目标设计在顺序、所有权或接口语义上不一致。

## 路径映射

### P-01 用户态中断（保持未实现）

| 项 | 内容 |
|---|---|
| 现行实现 | `trap_entry` 在 `privilege == 1` 时 `unimplemented!`；用户态中断分支只有 `todo!` 和一段不可达的 `push_prev_task`。[main_loop.rs:121](../../../src/main_loop.rs#L121)、[main_loop.rs:216](../../../src/main_loop.rs#L216) |
| 目标设计 | `privilege == 1` 表示**在用户态处理的中断**；本轮重构明确不做，保持未实现。 |
| 差异 | `缺失`（有意不实现），不属于影子任务 K 的范围。 |
| 受影响接口 | 无。 |
| 关联 Q | 无；不要在 C 阶段误实现为 K 路径。 |

### P-01A 用户态发生的内核态 trap（K 路径）

| 项 | 内容 |
|---|---|
| 现行实现 | 用户态进入内核态 trap 后，现行代码按 `privilege == 0` 当作内核任务处理；没有 K，也没有 `IN_KERNEL == false` 分支。[main_loop.rs:63](../../../src/main_loop.rs#L63) |
| 目标设计 | OS trap 入口先取得 trap 发生前的特权级：汇编入口只能从 trap 上下文的寄存器位取得（如 `sstatus.SPP`），Rust 入口可直接使用 `IN_KERNEL` 或等价上下文；参数 0/1 且该值表示 trap 发生前处于用户态（`IN_KERNEL == false`）时，把上下文保存到 per-CPU K；`CURRENT_TASK = K`，`K.pid = U.pid`，`IN_KERNEL = true`，K 状态 `Blocked`；入队 `TrapItem(is_shadow = true)`，唤醒 handler。[scheduling-loop/design.md:101](../../design/scheduling-loop/design.md) |
| 差异 | `缺失`。用户态发生的内核态 trap 与“内核态自身被 trap”不同，现行路径没有区分；K 的取得、`is_shadow`、handler 唤醒都没有实现。 |
| 受影响接口 | `register_shadow_task`/`current_shadow_task`；`TrapInfo::from_task` 的入参是 K（K 也是 trap 上下文的内核态任务，不需要为 K 改语义）；`Task::pid/set_pid`；`Context`/汇编入口。 |
| 关联 Q | Q-058 已关闭（OS 通过 `current_shadow_task()` 取得 K）；Q-061/Q-070 已关闭（handler 由 OS 创建并登记，只在启动时创建）。 |

### P-02 内核态同步 trap / 异常

| 项 | 内容 |
|---|---|
| 现行实现 | `trap_type == 0 && privilege == 0`：分配 trap 栈，取 `CURRENT_TASK`，`set_state(Blocked)`，`push_prev_task(Blocked)`，然后 `push_trap(task, Some(task), cpu_id)`，返回 `kschedule`。[main_loop.rs:63](../../../src/main_loop.rs#L63) |
| 目标设计 | 参数 0 且 `IN_KERNEL == true`：当前内核任务状态置 `Blocked`，把任务和 `TrapInfo(is_shadow = false)` 入队，随后直接进入 `kschedule`；不再调用 `push_prev_task`。[scheduling-loop/design.md:105](../../design/scheduling-loop/design.md) |
| 差异 | `部分对齐`。任务来源一致，但 `TrapItem` 没有 `is_shadow`；现行代码在 `push_trap` 前调用 `push_prev_task`，目标改为直接 `kschedule`（Q-059 已关闭）。 |
| 受影响接口 | `TrapItem`、`Scheduler::push_trap`。 |

### P-03 内核态中断

| 项 | 内容 |
|---|---|
| 现行实现 | `trap_type == 1 && privilege == 0`：处理 `IS_SLEEPING`，分配/复用 trap 栈，先 `push_trap(None, None)`，再把当前任务置 `Ready` 并 `push_prev_task(Ready)`；休眠上下文直接返回 `kschedule`。[main_loop.rs:131](../../../src/main_loop.rs#L131) |
| 目标设计 | 参数 1 且 `IN_KERNEL == true`：当前内核任务状态置 `Ready`，`TrapInfo(is_shadow = false)` 入队；若当前任务是 K 或 idle，则不放入就绪队列，否则放入。随后进入 `kschedule`。中断可由任意 vspace 处理。[scheduling-loop/design.md:106](../../design/scheduling-loop/design.md)、[trap.md:70](../../design/trap.md) |
| 差异 | `部分对齐`。中断任务来源一致；`is_shadow` 缺失；现行经 `push_prev_task` 把任务放入就绪队列，目标改为直接入队并对 K/idle 跳过入队；“休眠上下文”属于现行 `wait_for_runnable_task` 机制，目标删除并改为 idle 任务（Q-063/Q-069）。 |
| 受影响接口 | `TrapItem`、`IS_SLEEPING`/等待上下文、idle 任务。 |
| 关联 Q | Q-063/Q-069 已关闭（idle 由调度器管理）。 |

### P-04 `push_prev_task`

| 项 | 内容 |
|---|---|
| 现行实现 | `Ready`：按任务归属放入内核调度器或任务 pid 对应的用户调度器；`Exited`：`dealloc`；`Blocked`：有 `block_queue_id` 时在状态锁内 `block_or_resume`，取得通知则递归放回就绪队列。[main_loop.rs:491](../../../src/main_loop.rs#L491) |
| 目标设计 | 按 `TaskState` 放入就绪/阻塞队列或释放；`Blocked` 且带 `block_queue_id` 时在队列锁临界区内先降低信号量再判断；`Ready`/`Blocked`/`Exited` 之外报错。[scheduling-loop/design.md:110](../../design/scheduling-loop/design.md) |
| 差异 | `部分对齐`。主体逻辑一致；`Blocked` 不带 id 时目标设计“无操作”，现行代码也是无操作；目标新增 `Ready` 以外状态报错，现行是 `_state => {}`。`trap_entry` 不再调用本函数（Q-059）；K 和 idle 不应进入本函数对应的就绪队列，需由 `trap_entry` 特殊处理。 |
| 受影响接口 | `TaskState`、阻塞队列、`push_task`。 |

### P-05 `kschedule`

| 项 | 内容 |
|---|---|
| 现行实现 | `kschedule` 循环：`process_schedule` → `ktask_schedule`；返回 2 时 `wait_for_runnable_task` 后重试；没有 K 分支。[main_loop.rs:368](../../../src/main_loop.rs#L368)、[main_loop.rs:576](../../../src/main_loop.rs#L576) |
| 目标设计 | 更新内核调度器最高优先级；读 K 状态：`Ready` → 按 K.pid 切换地址空间并更新 `CURRENT_VSPACE` → `run_shadow_task`；`Blocked` → 只选内核任务，没有则选 idle；`Running` → 进程选择后选内核任务或 `into_user`；任务只从就绪队列取，不再遍历事件源；没有可运行任务时选 idle。[scheduling-loop/design.md:126](../../design/scheduling-loop/design.md) |
| 差异 | `缺失`。K 分支（含 K 的地址空间切换）、`run_shadow_task`、`into_user` 进入用户调度器都不存在；任务来源仍是事件源数组，需改为仅就绪队列；现行 `ktask_schedule` 会代替用户调度器选用户任务，与 I-02 冲突。 |
| 受影响接口 | `TaskState`、`Context::into_user`、`Scheduler::pop_task`、优先级。 |
| 关联 Q | Q-064/Q-066 已关闭。 |

### P-06 `uschedule`

| 项 | 内容 |
|---|---|
| 现行实现 | `uschedule(stack_status)` 循环：`process_schedule` → `utask_schedule`；本进程有任务则 `set_current_task` 后返回 0（汇编进入 `run_task`）；否则 `into_kernel`。[main_loop.rs:391](../../../src/main_loop.rs#L391)、[main_loop.rs:623](../../../src/main_loop.rs#L623) |
| 目标设计 | 先从接收队列迁移任务、写 TCB、置状态/action、入就绪队列；接收队列优先级重置；更新进程/全局优先级；比较后决定 `into_kernel` 或从本进程就绪队列取任务（不再遍历事件源）；本进程取不到任务时 `into_kernel`，由内核选择 idle；`kschedule` 从第 1 步进入。[scheduling-loop/design.md:140](../../design/scheduling-loop/design.md) |
| 差异 | `缺失`接收队列迁移和优先级协议；任务来源仍是事件源数组，需改为仅就绪队列；`utask_schedule` 只处理“本进程/其它进程”两分支，没有“当前 > 全局则陷入内核”的比较；进入位置也不是设计规定的第 1 步。 |
| 受影响接口 | 接收队列、`Task` 唤醒数据、优先级、`Context::into_kernel`。 |
| 关联 Q | Q-060/Q-062/Q-065 已关闭；Q-067（从 kschedule 进入也走第 1 步搬运）。 |

### P-07 `run_task`

| 项 | 内容 |
|---|---|
| 现行实现 | 协程：按 `stack_status` 取空栈，经 `coroutine_trampoline` 进 `run_coroutine`；线程：取线程栈后 `run_thread`。`run_coroutine` 用 `IrqSave` 恢复/关闭中断、`poll`、按 action 设置状态并 `push_prev_task`。[main_loop.rs:683](../../../src/main_loop.rs#L683)、[main_loop.rs:774](../../../src/main_loop.rs#L774)、[main_loop.rs:888](../../../src/main_loop.rs#L888) |
| 目标设计 | 用 `context_type()` 替代 `is_coroutine()` 判断：`Coroutine` 走协程分支；`Thread`/`Trap` 走线程栈分支。设置 `Running`；`Trap` 用 `restore_trap_context()`，`Thread` 用 `restore_thread_context()`；协程恢复中断后 `poll`，返回后保存中断并关中断，按 `SchedAction` 设置状态并 `push_prev_task`。[scheduling-loop/design.md:170](../../design/scheduling-loop/design.md) |
| 差异 | `部分对齐`。现行用 `is_coroutine()` 二分支、`restore_context()` 通用恢复；目标改为 `context_type()` 三分支和 `restore_thread_context()`/`restore_trap_context()`；`IrqSave` 要换成 `Irq` interface；线程栈“若调度器运行在空栈则回收”与现行 `stack_status` 参数需要对齐。 |
| 受影响接口 | `Irq`、`Task::set/get_irq_state`、`Task::context_type`、`Task::restore_*`、栈。 |

### P-08 `run_shadow_task`

| 项 | 内容 |
|---|---|
| 现行实现 | 没有该函数。内核态运行用户任务由 `krun_utask` + `run_coroutine_into_user`/`run_thread_into_user` 完成；内核直接恢复用户任务并设置 `IN_KERNEL = false`。[main_loop.rs:731](../../../src/main_loop.rs#L731)、[main_loop.rs:897](../../../src/main_loop.rs#L897) |
| 目标设计 | 回收空栈、`current_stack = K` 的栈、K 状态 `Running`、`CURRENT_TASK = U`、调用 `K.restore_trap_context()` 恢复 K 保存的用户 trap 上下文；地址空间由 `kschedule` 的 K `Ready` 分支切换。[scheduling-loop/design.md:190](../../design/scheduling-loop/design.md) |
| 差异 | `缺失`。`krun_utask` 的职责是“内核选用户任务并直接恢复”，与目标“只恢复 K”不同，不能直接改名复用。 |
| 受影响接口 | `Task::restore_trap_context`、`Task::restore_thread_context`、`Task::context_type`；`Context::into_user_context` 删除。 |

### P-09 `trap_handler`

| 项 | 内容 |
|---|---|
| 现行实现 | `TrapWaitQueue` 是事件源；共享 `idle_handlers` 阻塞队列，池空时调用 `TrapInfo::new_handler` 新建；handler 按运行时的 `cpu_id()` 选择队列；处理前 `handler.set_pid(pid)` 并 `switch_vspace(pid)`；处理后按任务状态置 `Ready`/`Exited` 并放回任务所属调度器。[trap_wait_queue.rs:114](../../../src/schedule/trap_wait_queue.rs#L114)、[trap_wait_queue.rs:201](../../../src/schedule/trap_wait_queue.rs#L201) |
| 目标设计 | 每 CPU 一个 handler，只在初始化时创建；handler 循环从固定 cpuid 的队列取 trap、不阻塞；不调用 `switch_vspace`；调用 `TrapInfo::handle`：返回 0 时 handler 唤醒；返回 1 时已委派、handler 不唤醒；返回 -1 时暂时 panic；耗时/阻塞/跨 vspace 由 handle 创建属于目标 vspace 的子服务任务（子服务任务不切 vspace；创建动作可以发生在另一个 vspace）。[trap.md:34](../../design/trap.md)、[scheduling-loop/design.md:203](../../design/scheduling-loop/design.md) |
| 差异 | `冲突`。共享池/动态创建、运行时选队列、handler 内切换 vspace、`TrapItem` 无 `is_shadow` 都与目标相反。 |
| 受影响接口 | `register_trap_handler`、`complete_trap`、`TrapItem`、`Scheduler::push_trap`、`switch_vspace`、`Task::pid/set_pid`。 |
| 关联 Q | Q-058/Q-061/Q-070 已关闭。 |

### P-10 `thread_entry`

| 项 | 内容 |
|---|---|
| 现行实现 | `CPU_NUM > 1` 或 `!is_coroutine()` 时切换到空栈；`thread_entry_phase2` 用 `set_action(JustBlock)` 读取旧 action，按 `Yield/Block/Exit/JustBlock` 设置状态并 `push_prev_task`；返回特权级/栈状态编码。[main_loop.rs:254](../../../src/main_loop.rs#L254)、[main_loop.rs:280](../../../src/main_loop.rs#L280) |
| 目标设计 | 多核或 `context_type() != Coroutine` 时切换到空栈；`SchedAction` 设为 `JustBlock` 后按旧 action 设置 `Ready/Blocked/Exited`；`JustBlock` 表示线程等待外部 Waker（`park_current`），不放入阻塞队列；进入 `push_prev_task`。[scheduling-loop/design.md:229](../../design/scheduling-loop/design.md) |
| 差异 | `部分对齐`。`is_coroutine()` 要换成 `context_type() != Coroutine`；其余路径一致；`Irq` 替换。`thread_entry` 仍假设调用时已关中断，这与 A1 的 `resched` 约定一致。 |
| 受影响接口 | `Irq`（间接）。 |

### P-11 优先级与进程选择

| 项 | 内容 |
|---|---|
| 现行实现 | `process_schedule` 调 `ProcessInfoTable::highest_prio_process` 扫描 `ProcessInfo.highest_prio[cpu]`；调度器在 `pop_task`/`push_task` 时通过 `update_prio` 写入该字段；`hightest_priority` 从事件源数组计算。[main_loop.rs:555](../../../src/main_loop.rs#L555)、[process_info.rs:104](../../../src/schedule/process_info.rs#L104)、[scheduler.rs:289](../../../src/schedule/scheduler.rs#L289) |
| 目标设计 | `kschedule` 在进程选择阶段更新全局优先级；`uschedule` 在任务选择阶段更新；VVAR 只共享最高优先级；内核计算同时计入接收队列与就绪队列。新实现中优先级**不是 per-CPU**：每个进程只有一个综合最高优先级，需合并不同核心的 `highest_prio`；idle 不贡献优先级。[scheduling-loop/design.md:132](../../design/scheduling-loop/design.md)、[cross-process-wake.md:74](../../design/cross-process-wake.md) |
| 差异 | `部分对齐`。现行 `ProcessInfo.highest_prio` 是 `[AtomicIsize; CPU_NUM]`（per-CPU），目标要改为每进程一个值并合并各核心优先级；现有没有接收队列项；`process_schedule` 的扫描方式与“kschedule 更新”时机不同。 |
| 受影响接口 | `ProcessInfo.highest_prio`、`update_prio`、`Scheduler::pop_task`、接收队列。 |
| 关联 Q | Q-060/Q-062/Q-065 已关闭。 |

### P-12 栈与 `take_current_stack`

| 项 | 内容 |
|---|---|
| 现行实现 | 用户栈池 `STACK_HANDLER: LazyInit<SpinMutex<StackHandler>>`，`StackHandler` 内部数组按 CPU 分槽但只有一把锁；内核栈池 `KERNEL_STACKS: SpinMutex<StackHandler>` 全局一把锁；`take_current_stack` 按任务特权级选池。[current.rs:126](../../../src/current.rs#L126)、[stack/handler.rs:92](../../../src/stack/handler.rs#L92)、[api.rs:414](../../../src/api.rs#L414) |
| 目标设计 | 用户栈池和内核栈池都按 CPU 隔离；用户栈池仍由调度模块访问用户态 `StackHandler`，按 per-CPU 获取后传给 `Context::into_user`；删除 `set_current_stack` 的跨 CPU 使用检查；删除 VVAR 中的 `KERNEL_SCHEDULER`/`KERNEL_STACKS`，改为内核私有数据（Q-019）。[trap.md:84](../../design/trap.md)、[scheduling-loop/design.md:286](../../design/scheduling-loop/design.md) |
| 差异 | `冲突`。用户栈池只有数据分槽、仍是一把共享锁，不满足 I-11 的同步前提；内核栈池同样只有一把全局锁且放在 VVAR；`run_task`/`thread_entry`/`krun_utask` 都从同一把锁取栈；跨 CPU 使用检查是为已解决的历史问题保留的，目标删除。 |
| 受影响接口 | `STACK_HANDLER`、`StackHandler`、`take_current_stack`、`Context::into_user`。 |
| 关联 Q | Q-035 已关闭；实现侧问题由 B3 处理，不需要新 Q。 |

### P-13 IRQ 接口

| 项 | 内容 |
|---|---|
| 现行实现 | 共享代码直接 `use kernel_guard::{BaseGuard, IrqSave}`：`api.rs` 的 `yield_now`/`exit`/`block`，`main_loop.rs` 的 `run_coroutine`，`trap_wait_queue.rs` 的 `trap_handler`；`Task::set_irq_state/get_irq_state` 使用 `<IrqSave as BaseGuard>::State`。[interface.rs:72](../../../src/interface.rs#L72)、[api.rs:436](../../../src/api.rs#L436)、[main_loop.rs:787](../../../src/main_loop.rs#L787) |
| 目标设计 | 新增 `Irq` interface：`disable() -> usize` / `restore(usize)`；用户态 no-op，内核态 `kernel_guard`；vtable 沿用特权级 + 地址空间机制。[irq-interface.md:46](../../design/irq-interface.md) |
| 差异 | `缺失`。没有 `Irq` trait/vtable；共享代码仍依赖 `kernel_guard`；IRQ state 仍是关联类型。 |
| 受影响接口 | `Irq`、`Task::set/get_irq_state`、所有 `IrqSave` 调用点。 |

### P-14 事件源与调度器结构

| 项 | 内容 |
|---|---|
| 现行实现 | `Scheduler` 持 `sources: RwLock<Vec<EventSourceEntry, EVENT_SORCE_NUM>>`，就绪队列和 trap 队列都作为事件源注册；`init_sources` 为用户态 vtable 做地址翻译；`pop_task` 遍历事件源。[scheduler.rs:52](../../../src/schedule/scheduler.rs#L52)、[scheduler.rs:102](../../../src/schedule/scheduler.rs#L102)、[event_source.rs:119](../../../src/schedule/event_source.rs#L119) |
| 目标设计 | 删除事件源 `sources` 数组；`Scheduler` 只保留 `ReadyQueue`；per-CPU `TrapWaitQueue` 移到内核私有状态；trap 队列不再计入优先级，handler 唤醒后进入就绪队列；通信队列在调度器外部。[communication.md:88](../../design/communication.md)、[trap.md:102](../../design/trap.md) |
| 差异 | `冲突`。`sources`、`EventSource`、`EVENT_SORCE_NUM`、`init_sources`、用户态 vtable 地址翻译都要删除或改写。 |
| 受影响接口 | `Scheduler`、`ReadyQueue`、`TrapWaitQueue`（内核私有 per-CPU）、`user_init`、`EventSource`。 |

### P-15 接收队列

| 项 | 内容 |
|---|---|
| 现行实现 | 没有接收队列。`block_queue::wake_task` 取出目标任务后调用 `wake_ready`，经 `push_task` 把任务放入目标进程就绪队列；跨进程时直接操作目标调度器。[block_queue.rs:288](../../../src/block_and_wake/block_queue.rs#L288)、[block_queue.rs:371](../../../src/block_and_wake/block_queue.rs#L371)、[api.rs:291](../../../src/api.rs#L291) |
| 目标设计 | 每进程 VVAR 接收队列；发送方写任务指针 + `u64` 数据 + 更新优先级，不碰目标就绪队列/TCB；目标 `uschedule` 搬运并写 TCB。[cross-process-wake.md:41](../../design/cross-process-wake.md)、[communication.md:102](../../design/communication.md) |
| 差异 | `缺失`。跨进程唤醒目前直接推目标就绪队列，与 I-01/I-03 相反。 |
| 受影响接口 | `wake`/`wake_task` 语义限制为同进程用户任务/内核任务；跨进程使用新的接收队列接口；`Task::set_wake_data`、`ProcessInfo`、`VvarData`、`uschedule`。 |
| 关联 Q | Q-060/Q-062/Q-065 已关闭。 |

### P-16 空闲等待与 idle

| 项 | 内容 |
|---|---|
| 现行实现 | `wait_for_runnable_task` 使用 `SCHEDULER_WAIT_CONTEXT` 作为等待上下文，设置 `IS_SLEEPING`，二次检查无任务后 `wait_irqs()`（`wfi`）。[main_loop.rs:438](../../../src/main_loop.rs#L438)、[current.rs:31](../../../src/current.rs#L31) |
| 目标设计 | 不使用 `SCHEDULER_WAIT_CONTEXT`；OS 使用 `api::idle_entry()` 创建并 `register_idle_task` 登记 per-CPU 内核 idle 任务（pid=0，入口包含 `wfi`，不要求独立内核栈），调度器保存并管理；idle 不进就绪/阻塞队列、不贡献优先级；就绪队列和接收队列都取不到任务时选 idle；用户调度器取不到任务时 `into_kernel`，由内核选 idle。[concurrency-and-idle.md](../../design/concurrency-and-idle.md) |
| 差异 | `冲突`（删除等待上下文/`IS_SLEEPING`）且 `缺失`（idle 创建/登记/选择、trap_entry 的 K/idle 例外）。 |
| 受影响接口 | `SCHEDULER_WAIT_CONTEXT`、`IS_SLEEPING`、`wait_irqs`、`api::idle_entry`、`register_idle_task`、初始化、`kschedule`/`uschedule`。 |
| 关联 Q | Q-063/Q-069 已关闭。 |

### P-17 `Context` 与汇编入口

| 项 | 内容 |
|---|---|
| 现行实现 | `Context::into_user(ustack)` 文档约定“在空栈中进入 `run_task`”；`into_user_context(task)` 用于内核直接恢复用户线程；`trap_type == 2` 返回 `utok_schedule`；汇编有 `raw_utok_schedule`/`raw_krun_utask`。[interface.rs:104](../../../src/interface.rs#L104)、[main_loop.rs:415](../../../src/main_loop.rs#L415)、[arch/riscv.rs:294](../../../src/arch/riscv.rs#L294) |
| 目标设计 | `kschedule` 通过 `into_user` 进入用户态 `uschedule` 的第 1 步；内核→用户不再由内核选用户任务；`run_shadow_task` 恢复 user trap；`utok_schedule`/`krun_utask` 不再需要。[scheduling-loop/design.md:168](../../design/scheduling-loop/design.md)、[scheduling-loop/design.md:261](../../design/scheduling-loop/design.md) |
| 差异 | `冲突`。`into_user` 的进入点语义要改；`into_user_context` 删除，由 `restore_trap_context` 替代；汇编标签/返回值协议要重写。 |
| 受影响接口 | `Context::into_user`、`Context::into_user_context`、`arch/riscv.rs`、`arch/x86.rs`。 |
| 关联 Q | Q-064 已关闭。 |

### P-18 初始化

| 项 | 内容 |
|---|---|
| 现行实现 | `kernel_init_main/secondary`：创建 `SCHEDULER_WAIT_CONTEXT`，初始化内核调度器/栈；`process_init`：注册进程、初始化用户调度器和用户栈池；`user_init`：初始化事件源。[api.rs:41](../../../src/api.rs#L41)、[api.rs:153](../../../src/api.rs#L153)、[api.rs:258](../../../src/api.rs#L258) |
| 目标设计 | 每 CPU 创建 K、由 OS 创建并登记 handler、登记 idle 任务、初始化 per-CPU 栈池（用户/内核；内核栈池为私有数据）；事件源删除；接收队列加入 VVAR。[kernel-shadow-task.md:52](../../design/kernel-shadow-task.md)、[trap.md:63](../../design/trap.md) |
| 差异 | `部分对齐`。初始化骨架可复用，但 K、per-CPU handler、idle 登记、per-CPU 栈锁、接收队列都缺失；等待上下文要删除。 |
| 受影响接口 | `kernel_init_*`、`process_init`、`user_init`、`VvarData`。 |

### P-19 顺序/竞态差异汇总

| 编号 | 现行顺序 | 目标设计顺序 | 结论/风险 |
|---|---|---|---|
| O-01 | 同步 trap：`set_state(Blocked)` → `push_prev_task` → `push_trap` | `set_state(Blocked)` → `push_trap` → `kschedule` | 已解决（Q-059）：`trap_entry` 不再调用 `push_prev_task`，handler 提前置 `Ready` 不会与后续入队冲突。[main_loop.rs:93](../../../src/main_loop.rs#L93) |
| O-02 | 中断：`push_trap` → `set_state(Ready)` → `push_prev_task` | `set_state(Ready)` → `push_trap` → 放入就绪队列 → `kschedule` | 已解决（Q-059）：不再经过 `push_prev_task`；中断任务直接进入就绪队列。 |
| O-03 | `kschedule` 内循环等待并重试 | `kschedule` 单次选择，无任务时选 idle 任务 | 现行 `wait_for_runnable_task` 与 Q-018 冲突；Q-063/Q-069 已关闭（idle 由调度器管理）。 |
| O-04 | `utask_schedule` 先比较“是否本进程”，再由 kschedule 选用户任务 | `uschedule` 先比较当前/全局，再取任务 | 现行“内核替用户选任务”与 I-02 冲突；Q-064 已关闭。 |

## 覆盖检查

| 设计入口 | 映射 | 状态 |
|---|---|---|
| trap 入口（OS 约定） | P-01/P-01A/P-02/P-03/P-17 | 缺失/缺失/部分/部分 |
| `trap_entry` | P-01/P-01A/P-02/P-03 | 缺失（有意）/缺失/部分/部分 |
| `push_prev_task` | P-04 | 部分 |
| `kschedule` | P-05 | 缺失 |
| `uschedule` | P-06 | 缺失 |
| `run_task` | P-07 | 部分 |
| `run_shadow_task` | P-08 | 缺失 |
| `trap_handler` | P-09 | 冲突 |
| `thread_entry` | P-10 | 部分 |
| 优先级/进程选择 | P-11 | 部分 |
| 栈/`take_current_stack` | P-12 | 冲突 |
| IRQ | P-13 | 缺失 |
| 事件源/调度器 | P-14 | 冲突 |
| 接收队列 | P-15 | 缺失 |
| 空闲等待 | P-16 | 冲突/缺失 |
| 初始化 | P-18 | 部分 |

## 结论

- 目标设计的主干路径中，`thread_entry` 和 `run_task` 的协程部分最接近现状；`kschedule`/`uschedule`/`run_shadow_task`/用户 trap 入口/接收队列基本缺失。
- 仍有两处属于“顺序或所有权冲突”，不能按现状改名实现：内核替用户选任务（O-04）、事件源/trap 队列接入（P-14）。同步 trap 的入队顺序（O-01）已由 Q-059 的 `trap_entry` 修改解决。
- Q-058–Q-067、Q-069–Q-071 已全部关闭；`Task` 恢复接口拆分为 `restore_thread_context`/`restore_trap_context`，新增 `context_type`，删除 `into_user_context`；Q-066/Q-067 由 K 完成与接收队列搬运时序覆盖，不新增接口。
- 所有 `design/` 文档已按用户确认标为 `decided`；`decided` 表示目标已批准，剩余 P1 项在对应 C 切片前关闭。

## 相关文档

- [B2：接口变更表](b2-interface-changes.md)
- [B3：改动清单与依赖](b3-change-inventory.md)
- [B4：验证方案](b4-validation.md)
- [调度循环设计](../../design/scheduling-loop/design.md)
- [trap 处理](../../design/trap.md)
- [内核影子任务](../../design/kernel-shadow-task.md)

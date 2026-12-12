---
status: concluded
applies_to:
  - src/interface.rs
  - src/current.rs
  - src/schedule
  - src/stack
  - src/api.rs
---

# B2：接口变更表

> 本文是 C 阶段实施前的**评审提案**，不是已经批准的决定。Q-058–Q-067、Q-069–Q-075 已全部关闭；Q-066/Q-067 只涉及时序/并发边界，不新增接口。其余带“待确认”的项在改代码前需要逐项确认。

## 问题与方法

**问题**：B1 找到的差异中，哪些会改变 OS 可见的接口（`Task`/`Context`/`TrapInfo`/`Irq`/初始化函数），哪些只是调度模块内部结构；接口变更的旧行为、新行为和理由必须一次写清。

**方法**：

- 只列“调用方需要改代码或改约定”的项；纯内部重命名不进入本表。
- “受影响 OS 代码”指 OS 的 `Task`/`TrapInfo`/`Context` 实现、汇编 trap/线程入口和初始化调用点。
- 变更级别：`签名`（参数/返回类型变）、`语义`（签名不变但行为变）、`删除`、`结构`（共享数据/布局）、`新增`。

## 1. `Task` 接口

| 编号 | 旧 | 新 | 理由 | 受影响 OS 代码 | 级别 |
|---|---|---|---|---|---|
| T-01 | `set_irq_state(state: <IrqSave as BaseGuard>::State)` / `get_irq_state() -> <IrqSave as BaseGuard>::State` | `set_irq_state(state: usize)` / `get_irq_state() -> usize` | 共享代码不能依赖 `kernel_guard`；`Irq` 接口使用 `usize`。[irq-interface.md](../../design/irq-interface.md) | `Task` 实现的签名和 TCB 字段 | 签名 |
| T-02 | `TaskState::Blocking` 存在，`block_queue` 仍匹配它 | 删除 `Blocking`；只保留 `Ready/Running/Blocked/Exited` | Q-001；目标状态机不再需要过渡态，阻塞入队与状态修改在同一临界区完成 | `Task` 实现的状态机、OS 设置 `Blocking` 的代码 | 删除 |
| T-03 | 没有唤醒数据接口；消息数据无法经 `Task` 写入 TCB | 增加 `set_wake_data(&self, data: u64)`；不提供 getter，任务从自身 TCB 读取 | Q-060：接收方搬运时写 `u64` 到 TCB；发送方不能调用目标 `Task` | `Task` 实现的 TCB 字段；写入需保证单次原子 `u64` 写 | 新增；Q-060 已关闭 |
| T-04 | `pid()`/`set_pid()` 表示任务所属地址空间 | 不变；K 使用被中断用户任务 U 的 pid | K 的归属与恢复路径 | `Task` 实现；K 的创建 | 语义 |
| T-05 | `is_kernel()` 表示任务特权级 | 不变；K 必须是内核任务 | 区分 K 与普通内核任务、决定 `push_prev_task` 的去向 | `Task` 实现 | 语义 |
| T-06 | `dealloc()` 无额外约定 | 不变：只在任务按状态机到达 `Exited` 后调用；OS 维护时任务不在队列/不持锁 | Q-032 | `Task` 实现的释放逻辑 | 语义 |
| T-07 | `restore_context()` 同时用于线程上下文和 trap 上下文 | 拆分为 `restore_thread_context()`（同特权级）和 `restore_trap_context()`（执行 `sret`/`iret`） | Q-064：避免 OS 按 TCB 类型猜语义 | `Task` 实现；`run_task`/`run_shadow_task` 调用点 | 签名/语义 |
| T-08 | 没有上下文类型查询；只有 `is_coroutine() -> bool` | 新增 `context_type(&self) -> ContextType`，取值为 `Thread`/`Coroutine`/`Trap`；删除 `is_coroutine()` | `run_task`/`thread_entry` 据此选择协程分支、`restore_trap_context` 或 `restore_thread_context`；K 固定为 `Trap`；`is_coroutine` 无法表达 trap 上下文 | `Task` 实现；OS 保存上下文时维护该信息 | 新增/删除 |
| T-09 | `state`/`set_state`/`set_action` 没有明确同步契约 | 状态锁保护 `TaskState` 与 `SchedAction`；访问器自身不获取锁，调用方必须持有 `state_lock`；锁覆盖完整读改写和与队列/通知的原子衔接 | Q-076：消除无锁访问和跨核竞态；当前任务等现有无锁路径需审计/改造 | `Task` 实现；调度器所有状态/action 调用点 | 语义；Q-076 |
| T-10 | 线程没有外部 Waker/停车入口，Waker 仅由协程 `poll(cx)` 获得 | 新增 `current_task_waker() -> Waker` 和 `park_current()`；线程/协程共用 Waker 唤醒路径，线程用 `JustBlock` 停车 | Q-077：外部等待队列可保存 Waker 并直接 `wake`；不公开裸 `wakeup_task` | `api`/调度器；外部等待队列 | 新增；Q-077 |

**说明**：T-03 已确定为只提供 `set_wake_data(u64)`、不提供 getter，任务从自身 TCB 读取。`u64` 单次原子写以 64 位目标为前提；若支持 32 位目标，需要另定原子写方案或排除该目标。

## 2. `Context` 接口

| 编号 | 旧 | 新 | 理由 | 受影响 OS 代码 | 级别 |
|---|---|---|---|---|---|
| C-01 | `into_user(ustack: usize)`：文档约定“在空栈中进入 `run_task`” | 签名不变；约定改为“在空栈中进入 `uschedule` 第 1 步” | 目标设计由内核选进程后进入用户调度器，不再由内核替用户选任务；`kschedule` 明确从第 1 步进入 | OS 的 `Context::into_user` 汇编/入口实现；`uschedule` 入口参数 | 语义；Q-064 |
| C-02 | `into_user_context(task: *const ())`：内核直接恢复用户线程上下文 | 删除 | 目标路径统一为 `kschedule → into_user → uschedule → run_task`；K 的用户 trap 上下文改由 `Task::restore_trap_context()` 恢复 | OS 删除 `run_thread_into_user` 和 `into_user_context` 实现 | 删除；Q-064 |
| C-03 | `into_kernel()`：进入 `trap_entry` 参数 2，后续走 `utok_schedule` | 签名不变；约定为进入 `trap_entry` 参数 2，后续走 `kschedule` | 目标没有 `utok_schedule`；用户态主动陷入内核后直接由内核调度 | OS 的 `into_kernel` 入口实现不变；共享代码改跳转 | 语义 |

**说明**：C-01 只改语义、不改签名，因此容易被忽略；OS 侧如果把 `into_user` 的返回地址写死到 `run_task`，必须同步改。C-02 已确认删除：K 的恢复改用 `Task::restore_trap_context()`，不再保留 `into_user_context`。

## 3. `TrapInfo` 接口

| 编号 | 旧 | 新 | 理由 | 受影响 OS 代码 | 级别 |
|---|---|---|---|---|---|
| R-01 | `from_task(task)`：从被 trap 的任务取 trap 信息 | 不变：传入的总是 trap 上下文的内核态任务；K 与内核态被 trap 的任务同属这一类，不需要为 K 专门改语义 | K 的上下文就是 trap 上下文；不需要区分“K 特殊语义” | `TrapInfo` 实现；OS trap 入口需要取得 K | 语义不变；Q-058 已关闭 |
| R-02 | `handle(&self, task: Option<*const ()>)`：处理 trap | `handle(task: Option<*const ()>, is_shadow: bool) -> isize`；`0`：未委派、处理成功，handler 负责唤醒；`1`：已委派子服务任务，由子服务任务调用 `complete_trap(task, is_shadow)`，handler 不唤醒；`-1`：失败，handler 暂时 panic。实现内部判断内联/耗时/阻塞/跨 vspace；handler 不再自行决定唤醒 | Q-033/Q-024/Q-075/Q-078；`is_shadow` 区分 K 与普通内核任务 | `TrapInfo` 实现；handler 调用点 | 签名/语义 |
| R-03 | `new_handler(scheduler)`：创建 trap 处理任务；池空时也会调用 | 删除；OS 创建每个 CPU 的 handler，调用 `register_trap_handler(cpu_id, task) -> bool` 交给调度器；调度器校验唯一并阻塞到对应 trap 队列；重复/非法登记返回 `false`；之后不再创建 handler | Q-070：统一 OS 创建/调度器登记，去掉调度器侧创建回调；C3–C6 中间态允许 `new_handler` 空实现/占位（Q-073） | OS 初始化代码；`TrapInfo` 实现 | 删除 + 新增；Q-070/Q-073 |
| R-04 | `dealloc()`：每个 `from_task` 创建的实例调用一次 | 不变 | 生命周期由调度模块管理 | `TrapInfo` 实现 | 语义 |
| R-05 | 没有供 OS 取得/登记 K 的接口 | 新增只读 `current_shadow_task() -> *mut ()`，返回已登记的 per-CPU K；新增 `register_shadow_task(cpu_id, task) -> bool`，OS 创建 K 后登记，调度器校验唯一并保存私有指针；重复/非法登记返回 `false`；不放入 VVAR，不对用户态开放 | Q-058/Q-072：K 由 OS 创建/登记，OS 必须在调用 `trap_entry` 前把上下文保存到 K | OS trap 入口；内核初始化 | 新增 |
| R-06 | 没有“一条 TrapInfo 一个任务”的创建说明 | 耗时、阻塞、跨 vspace 三种情况由 `TrapInfo::handle` 创建子服务任务；该任务只处理这一条 TrapInfo，不访问 `TrapWaitQueue`，可阻塞/中断，不属于 handler 池；它从创建起属于目标 vspace，不在任务内切换 vspace，可以从一个 vspace 中创建属于另一个 vspace 的子服务任务 | 与 handler 区分；handler 不阻塞，子服务任务没有 handler 限制 | OS 的 `TrapInfo::handle` 实现 | 语义；Q-061 补充 |
| R-07 | 子服务任务完成后没有发布 K/原任务的接口 | 新增 `complete_trap(task, is_shadow) -> bool`：K 只置 `Ready`、不入队；普通内核任务置 `Ready` 并入队；task/参数按完成发布转移所有权；重复/已退出返回 `false` | Q-078：子服务任务由 OS 实现，不能直接操作状态/队列 | OS 子服务任务；`api`/调度器 | 新增；Q-078 |

**说明**：启动时由 OS 创建、`register_trap_handler` 登记的 handler 与后续新建的任务不是同一类型：

- handler：每 CPU 一个，启动时创建，循环从 `TrapWaitQueue` 取 TrapInfo；不阻塞；之后不再创建。
- 子服务任务：handler 在“耗时、可能阻塞、目标 vspace 不同”三种情况下通过 `TrapInfo::handle` 创建；只负责一条 TrapInfo，不直接访问 `TrapWaitQueue`，可阻塞/中断；它从创建起属于目标 vspace，不在任务内切换 vspace。跨 vspace trap 由在目标 vspace 创建的子服务任务处理；创建动作可以发生在另一个 vspace。**委派后由子服务任务负责把 K 置 Ready（普通内核任务入队）并释放自己，handler 不再唤醒。**
- 因此删除 `TrapInfo::new_handler`；OS 负责创建/登记 handler，不用于创建子服务任务。

**说明**：R-03/R-06 已区分两种角色：handler 由 OS 创建并登记；耗时/阻塞/跨 vspace 由 `TrapInfo::handle` 创建子服务任务。这样“handler 只创建一次”和“跨 vspace 新建子服务任务”不再冲突。

## 4. `Irq` 接口

| 编号 | 旧 | 新 | 理由 | 受影响 OS 代码 | 级别 |
|---|---|---|---|---|---|
| I-01 | 没有 `Irq`；共享代码直接 `kernel_guard::IrqSave` | 新增 `pub trait Irq { fn disable() -> usize; fn restore(state: usize); }` | Q-055；用户态/内核态需要不同实现，共享代码不能按编译目标选择 | `trait_interface!` 生成 vtable；OS/内核注册实现 | 新增 |
| I-02 | 没有 vtable 初始化 | 内核态在 `kernel_init` 前注册；用户态在使用调度器前注册 | I-06 初始化顺序 | `kernel_init_main/secondary`、`user_init` | 新增 |
| I-03 | `IrqSave` 出现在 `api.rs`、`main_loop.rs`、`trap_wait_queue.rs` | 共享代码只调 `Irq`；`kernel_guard` 只出现在内核实现 | I-01 | OS 内核实现；共享代码调用点 | 结构 |
| I-04 | `Task::set/get_irq_state` 使用 `IrqSave::State` | 使用 `usize` | 与 I-01 一致 | `Task` 实现 | 签名 |

**说明**：`trait_interface!` 的 vtable 选择沿用现有“特权级 + 地址空间”机制，不需要新增运行时判断；但用户态和内核态的初始化点必须明确，否则第一次 `disable` 会空指针。

## 5. 调度器、就绪队列、trap 队列、接收队列

| 编号 | 旧 | 新 | 理由 | 受影响 OS 代码 | 级别 |
|---|---|---|---|---|---|
| E-01 | `Scheduler.sources: RwLock<Vec<EventSourceEntry, EVENT_SORCE_NUM>>` | 删除 `sources` 数组；`Scheduler` 只保留 `ReadyQueue`；per-CPU `TrapWaitQueue` 移到内核私有状态 | D-003：通信队列外移；trap 队列是内核 per-CPU 资源，不属于每进程 Scheduler（Q-071） | 无直接 OS 接口；初始化/`user_init` 受影响 | 删除/结构 |
| E-02 | `schedule::event_source::{EventSource, EventSourceVtable}` | 删除模块；`ReadyQueue` 直接作为 `Scheduler` 字段和内部接口；`TrapWaitQueue` 移出 `Scheduler`，成为内核私有 per-CPU 状态 | 事件源数组删除；trap 队列不再属于 Scheduler（Q-071） | 无 | 删除 |
| E-03 | `ReadyQueue` 实现 `EventSource`，通过 vtable 调用 | 直接方法：`push_task`/`pop_task`/`hightest_priority`；去掉用户态 vtable 地址翻译 | 事件源删除后不再需要跨特权级函数指针 | 无 | 结构 |
| E-04 | `TrapWaitQueue` 是事件源；`TrapItem = (TrapInfo, Option<Task>)`；共享 `idle_handlers` | per-CPU 队列；`TrapItem { trap_info, task, is_shadow }`；每 CPU 一个 handler；队列满 panic | A4/Q-057/Q-061/Q-070 | `register_trap_handler`、`push_trap` 调用点 | 结构 |
| E-05 | `Scheduler::push_trap(trap_info, task, cpuid)` | 增加 `is_shadow`；不再更新事件源优先级，改为唤醒对应 handler；`trap_entry` 不再调用 `push_prev_task`，中断任务在入队后直接放入就绪队列 | trap 队列不计入优先级；Q-059 | `trap_entry` 调用点 | 签名/语义 |
| E-06 | `push_task_into_process(task, pid)`：内核可把任务放入任意进程就绪队列 | 删除或限制为“只用于本进程/内核任务”；跨进程只能写接收队列 | I-01：发送方不能直接改目标就绪队列 | OS 若使用该 API 需改 | 删除/语义 |
| E-07 | `wake(id)` / `wake_all(id, ...)` / `wake_task(id, task)`：唤醒后直接 `push_task` | 接口不变；语义限制为“仅唤醒同进程的用户任务（用户态）或内核任务（内核态）”；跨进程唤醒改用接收队列的新接口，不复用 `wake_task` | Q-041/D-005：跨进程路径需要携带目标任务+数据，不能直接推目标就绪队列 | OS 调用 `wake_task` 的语义边界 | 语义；Q-060 已关闭 |
| E-08 | 没有接收队列 | 新增每进程无锁 `ReceiveQueue`（VVAR），独立数组按 pid 索引；容量默认 16；条目含目标任务指针 + `u64` 数据；队列优先级字段；满时插入返回失败 | D-003/D-005 | `VvarData` 布局、`process_init`、`uschedule` | 新增；Q-065 已关闭 |

**说明**：`wake`/`wake_task` 不改签名，也不再承担跨进程唤醒；跨进程使用接收队列的新接口（目标任务 + `u64` 数据 + 失败返回）。这样同进程唤醒和跨进程唤醒的语义边界清楚，避免给 `wake_task` 增加不兼容的参数。

## 6. 优先级与进程选择

| 编号 | 旧 | 新 | 理由 | 受影响 OS 代码 | 级别 |
|---|---|---|---|---|---|
| P-01 | `ProcessInfo.highest_prio[cpu]` 是 per-CPU 数组，只表示调度器就绪队列最高优先级 | 每个进程一个综合最高优先级（就绪队列 + 接收队列），由各核心的最高优先级合并得到；不再是 per-CPU 数组 | D-005/Q-044；新实现优先级不是 per-CPU | `ProcessInfo` 结构/初始化 | 结构/语义 |
| P-02 | `process_schedule` 扫描 per-CPU `highest_prio` 选进程 | `kschedule` 在进程选择阶段合并各核心最高优先级、更新每进程单值并选择；`uschedule` 在任务选择阶段更新全局 | Q-038；新实现优先级不是 per-CPU；避免用户调度器提前设置导致内核看到旧值 | 无直接 OS 接口 | 内部 |
| P-03 | `Scheduler::update_prio(prio, cpu_id)` 按 CPU 分槽写就绪队列优先级 | `update_prio` 不再按 CPU 分槽，写每进程一个综合优先级；各核心更新时合并；接收队列全部搬空后重置为最低 | 优先级更新协议；优先级不是 per-CPU | 无 | 内部 |
| P-04 | 没有“无在线任务”的进程选择路径 | 接收队列非空时目标进程仍参与进程选择；内核按接收队列优先级选进程，目标 `uschedule` 再搬运 | Q-044 | 无 | 语义 |

**说明**：发送方优先级来源不在调度模块范围内（Q-062 已关闭）：由进程自行约定，例如作为消息的一部分传递；调度模块只接收调用方给出的优先级并维护接收队列字段。

## 7. 栈、`take_current_stack` 与内核私有数据

| 编号 | 旧 | 新 | 理由 | 受影响 OS 代码 | 级别 |
|---|---|---|---|---|---|
| S-01 | `STACK_HANDLER: LazyInit<SpinMutex<StackHandler>>`：用户栈池一把锁；`set_current_stack` 有跨 CPU 使用检查 | per-CPU 用户栈池/锁，例如 `[LazyInit<SpinMutex<StackHandler>>; CPU_NUM]`；删除 `set_current_stack` 的跨 CPU 检查 | I-11：栈池及同步结构必须按 CPU 隔离；跨 CPU 检查是为已解决的历史问题保留的，per-CPU 隔离后不需要 | `process_init`/`user_init` 初始化；`Task` 无需改 | 结构 |
| S-02 | `take_current_stack` 取用户栈时锁全局 `STACK_HANDLER` | 只锁当前 CPU 的用户栈池 | 同上 | OS 的线程入口调用点不变 | 内部 |
| S-03 | `Context::into_user(ustack)` 的 `ustack` 由 `krun_utask` 从用户态 `StackHandler` 取 | 调度模块仍要访问用户态 `StackHandler` 取栈（通过用户 vDSO 私有数据/`get_user_data`），按 per-CPU 取栈后传入 `into_user`；签名不变 | Q-035 | OS `into_user` 实现不变；用户态 `StackHandler` 仍存在 | 语义 |
| S-04 | `KERNEL_STACKS` 全局一把锁，数组按 CPU 分槽 | 删除 VVAR 中的 `KERNEL_STACKS`；内核栈池改为内核私有数据并按 CPU 隔离 | Q-019：内核私有数据，用户态不可见 | 内核初始化/内核栈调用点 | 结构/私有数据 |
| S-05 | `KERNEL_SCHEDULER` 放在 VVAR | 删除 VVAR 槽；内核调度器指针改为内核私有数据 | Q-019：内核私有数据，用户态不可见 | `kernel_init_*`/`main_loop` | 结构/私有数据 |

**说明**：S-01 不是简单“给数组每个元素加锁”——`StackHandler` 的 `set_current_stack` 会跨 CPU 检查同一栈是否被占用；改成 per-CPU 后，这个跨 CPU 检查要么删除（依赖 per-CPU 隔离），要么保留一个独立的共享检查结构。B3 把它列为需要单独验证的点。

## 8. 初始化与 OS 约定

| 编号 | 旧 | 新 | 理由 | 受影响 OS 代码 | 级别 |
|---|---|---|---|---|---|
| N-01 | `kernel_init_main/secondary` 创建 `SCHEDULER_WAIT_CONTEXT` | 删除等待上下文；OS 创建 per-CPU K 并调用 `register_shadow_task(cpu_id, task) -> bool` 登记；由 OS 创建并 `register_trap_handler(cpu_id, task) -> bool` 登记 per-CPU handler、per-CPU 栈池（用户/内核；内核栈池为私有数据）；删除 VVAR 中的 `KERNEL_SCHEDULER`/`KERNEL_STACKS`；OS 通过 `register_idle_task(cpu_id, task)` 登记 per-CPU idle | Q-018/Q-019/Q-063/Q-070/Q-072/Q-074 已关闭 | 内核初始化调用点 | 语义 |
| N-02 | `process_init` 初始化用户调度器和用户栈池 | 增加接收队列初始化/清零；用户栈池改为 per-CPU | 接收队列生命周期与进程相同；内核栈池由 N-01 处理 | OS 进程创建代码 | 语义 |
| N-03 | `user_init` 初始化事件源 | 事件源删除后不再需要；是否与 `process_init` 合并由 Q-047 决定 | D-003 | OS 进程创建代码 | 语义 |
| N-04 | `process_drop` 注销进程表项 | 增加“接收队列无残留条目/无引用”的约定 | Q-056 生命周期 | OS 进程销毁代码 | 语义 |
| N-05 | `push_task_into_current`/`push_task`/`push_task_into_process` 文档只要求调用者关中断 | API 内部使用 `Irq` guard 关中断 | outside-loop-apis 已决定本轮 API 内关中断；Q-055 | OS 调用点不再需要额外关中断 | 语义 |
| N-06 | 没有 idle 入口和登记接口 | 新增 `api::idle_entry() -> !`（`pub extern "C"`，内含 `wfi` 循环）；新增 `register_idle_task(cpu_id: usize, task: *const ()) -> bool`；OS 用前者创建 pid=0 的 idle Task（不要求独立内核栈）后登记；调度器保存 per-CPU 指针 | Q-063/Q-069/Q-074：OS 创建、调度器管理；只在内核设置 | 内核初始化调用点 | 新增 |

**说明**：N-01 的 per-CPU 栈池到底在 `kernel_init_*` 还是 `process_init` 创建，取决于它属于内核私有数据还是用户 vDSO 私有数据。Q-019 已决定内核调度器和内核栈池改为内核私有数据；I-11 说“由调度模块管理、按 per-CPU 获取”，没有说存放位置；B3 把它列为依赖项。

## 已关闭的设计缺口

| Q | 结论 | 详见 |
|---|---|---|
| Q-019 | 删除 VVAR 中的 `KERNEL_SCHEDULER`/`KERNEL_STACKS`；内核调度器和内核栈池改为内核私有数据；用户态不可见 | [设计·trap](../../design/trap.md)、[Q-019](../../questions.md) |
| Q-058 | K 存放在内核私有数据；新增只读接口 `current_shadow_task() -> *mut ()` 供 OS trap 入口取得 K，不放入 VVAR；K 由 OS 创建/登记（Q-072） | [kernel-shadow-task.md](../../design/kernel-shadow-task.md)、[questions.md](../../questions.md) |
| Q-059 | `trap_entry` 不再统一进入 `push_prev_task`；中断任务入队后直接放入就绪队列，参数 2 直接进入 `kschedule` | [scheduling-loop/design.md](../../design/scheduling-loop/design.md)、commit `841d97a` |
| Q-062 | 本次调度模块不规定发送方如何取得优先级；由进程自行约定（例如作为消息的一部分） | [cross-process-wake.md](../../design/cross-process-wake.md#优先级更新协议) |
| Q-060 | `Task::set_wake_data(u64)`，不提供 getter，任务从 TCB 读取；单次原子写 | [cross-process-wake.md](../../design/cross-process-wake.md)、[communication.md](../../design/communication.md) |
| Q-061 | handler 创建（`new_handler`）部分由 Q-070 取代；每 CPU 一个、循环取 TrapInfo、不阻塞；子服务任务由 `TrapInfo::handle` 创建，不属于 handler 池、不访问队列 | [trap.md](../../design/trap.md)、[scheduling-loop/design.md](../../design/scheduling-loop/design.md) |
| Q-070 | OS 创建每 CPU handler，调用 `register_trap_handler(cpu_id, task) -> bool` 登记；删除 `TrapInfo::new_handler` | [trap.md](../../design/trap.md)、[c0-slices.md](../../plans/0003-scheduler-refactor/c0-slices.md) |
| Q-063 | OS 使用 `api::idle_entry()` 创建、`register_idle_task(cpu_id, task)` 登记 per-CPU idle；调度器管理选择；idle 不进就绪/阻塞队列、不贡献优先级；无任务时才选 idle | [concurrency-and-idle.md](../../design/concurrency-and-idle.md)、[scheduling-loop/design.md](../../design/scheduling-loop/design.md) |
| Q-069 | 仅内核设置 idle；每个 CPU 一个内核 idle 任务，用户进程/每进程每 CPU 不设 idle | [concurrency-and-idle.md](../../design/concurrency-and-idle.md) |
| Q-066 | K 完成先写结果、置 Ready，不进入就绪队列；直接恢复；跨核不主动通知，目标核由时钟中断唤醒 | [concurrency-and-idle.md](../../design/concurrency-and-idle.md) |
| Q-067 | `uschedule` 从第 1 步搬运接收队列；从 `kschedule` 进入也走第 1 步 | [concurrency-and-idle.md](../../design/concurrency-and-idle.md) |
| Q-065 | 每进程无锁队列 + 优先级字段；独立 `RECEIVE_QUEUES` 数组按 pid 索引；容量默认 16；满时返回失败；VVAR 安全边界是 API 约定 | [cross-process-wake.md](../../design/cross-process-wake.md#接收队列布局q-065) |
| Q-064 | `into_user` 签名不变、进入 `uschedule` 第 1 步；`restore_context` 拆为 `restore_thread_context`/`restore_trap_context`，新增 `context_type`（`Thread`/`Coroutine`/`Trap`）；删除 `into_user_context`；K 在 `kschedule` 切换地址空间后用 `restore_trap_context` | [Q-064 分析](q-064-context-restore.md)、[scheduling-loop/design.md](../../design/scheduling-loop/design.md) |
| Q-071 | `TrapWaitQueue` 从 `Scheduler` 移出；按 per-CPU 内核私有状态管理 | [trap.md](../../design/trap.md) |
| Q-072 | OS 创建每 CPU K，`register_shadow_task(cpu_id, task) -> bool` 登记；`current_shadow_task()` 返回已登记 K；调度器只保存/校验 | [kernel-shadow-task.md](../../design/kernel-shadow-task.md) |
| Q-073 | C3–C6 不依赖 OS handler 测例；`new_handler` 临时空实现/占位，C7 用 `register_trap_handler` 替换 | [trap.md](../../design/trap.md) |
| Q-074 | `api::idle_entry() -> !` 提供 idle 入口；OS 创建 idle Task 后 `register_idle_task` 登记 | [concurrency-and-idle.md](../../design/concurrency-and-idle.md) |
| Q-075 | `TrapInfo::handle(task, is_shadow) -> isize`：`0` 未委派（handler 唤醒）、`1` 已委派（子服务任务调用完成发布）、`-1` 失败（暂时 panic） | [trap.md](../../design/trap.md) |
| Q-078 | 子服务任务完成后调用 `complete_trap(task, is_shadow)`；`is_shadow` 区分 K 与普通内核任务；task/参数按完成发布转移所有权 | [trap.md](../../design/trap.md)、[os-contract.md](os-contract.md) |

## 结论

- 真正会改变 OS 代码的接口有 5 组：`Task`（T-01/T-02/T-03/T-07/T-08）、`Context`（C-01/C-02）、`TrapInfo`（R-01/R-03/R-05/R-06/R-07）、`Irq`（I-01/I-02）、初始化/唤醒 API（N-01–N-06、E-06/E-07）。
- 内部结构变更集中在事件源删除、trap 队列重写、接收队列新增、per-CPU 栈池；它们本身不改 OS 签名，但会改变调用顺序和初始化时机。
- Q-058–Q-067、Q-069–Q-075 已全部关闭：K 通过 `current_shadow_task()` 获取；`trap_entry` 不再调用 `push_prev_task`；`Task` 恢复接口拆分；发送方优先级来源由进程约定；handler 由 OS 创建并登记；idle 由 OS 登记、调度器管理；接收队列布局已定。
- `design/` 已按用户确认标为 `decided`。

## 相关文档

- [B1：路径映射](b1-path-mapping.md)
- [B3：改动清单与依赖](b3-change-inventory.md)
- [B4：验证方案](b4-validation.md)
- [IRQ 接口设计](../../design/irq-interface.md)
- [trap 处理](../../design/trap.md)
- [跨进程唤醒](../../design/cross-process-wake.md)
- [问题台账](../../questions.md)

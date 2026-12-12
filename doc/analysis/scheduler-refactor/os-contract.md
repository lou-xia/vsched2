---
status: draft
applies_to:
  - src/interface.rs
  - src/api.rs
  - src/main_loop.rs
  - src/current.rs
  - src/arch
  - src/schedule
---

# 调度器侧 OS 契约

> 职责边界与信任模型见 [design/os-boundary.md](../../design/os-boundary.md)；本文只列 **vsched2** 为适配 async-os 必须提供/保证的接口、ABI 和验证边界；OS 仓的具体改动见 [async-os 适配改动清单](../../../../async-os/docs/analysis/os-adaptation/required-changes.md)。两份分析分开评审，未来计划也分开。

## 1. vDSO 生成与 vtable ABI

| 契约 | 内容 | 验证 |
|---|---|---|
| 生成物 | `vdso/build.rs` 从 vsched2 生成 `libvsched2.so` 和 `libvsched2` wrapper；wrapper 的 `VdsoVTable` 由生成器写死符号偏移 | 重新生成后对比符号表；不能手改偏移 |
| vtable 集合 | 至少覆盖 `Task`/`Stack`/`Context`/`TrapInfo`/`SMP`/`VSpace`/`UserData`，新增 `Irq`；目标 `Task` 的 vtable 参数数量会变 | `init_vtable_*` 全部非空；kernel/user 两侧各初始化一次 |
| 用户/内核 vtable | 内核态与用户态各有一套 vtable；用户态不能调用内核实现 | 用户态 `into_kernel`/`Task` 调用不进入 kernel 函数 |
| 符号/入口 | `raw_trap_entry`、`raw_thread_entry`、`raw_run_task`、`raw_kschedule`、`raw_uschedule` 的入口约定 | OS 汇编/跳转表逐项核对 |
| VVAR | `VvarData` 增加接收队列；`get_vvar_data` 的 `vvar_size` 会变化 | `vdso/src/lib.rs` 的 `VVAR_PAGES`/映射大小足够；每进程/全局语义正确 |

## 2. `Task` 契约

目标接口（以 `src/interface.rs` 为准）：

- `state`/`set_state`；
- `set_action`/`state_lock_acquire`/`state_lock_release`；
- `priority`；
- `context_type() -> ContextType`（`Thread`/`Coroutine`/`Trap`），取代 `is_coroutine`；
- `is_kernel`/`pid`/`set_pid`；
- `resched`；
- `restore_thread_context`/`restore_trap_context`；
- `poll(&self, cx)`；
- `thread_stack`/`set_return_value`；
- `set_irq_state(usize)`/`get_irq_state() -> usize`；
- `set_wake_data(u64)`；
- `dealloc`。

### 状态/action 同步约定

- `state()`、`set_state()`、`set_action()` **自身不负责同步**；它们不获取、不释放状态锁。
- 调用方在读取或修改 `TaskState`/`SchedAction` 前必须持有该任务的 `state_lock`；这次临界区覆盖完整的读改写，以及需要与队列/通知原子衔接的操作。
- 不得在持有状态锁期间再次获取同一任务的状态锁；锁不可重入。
- 该约定适用于所有跨核或可能被其它执行流观察的任务；现有实现中当前任务路径的无锁调用见 [Q-076](../../questions.md)。

### 外部等待与 Waker

归属选择与替代方案见 [D-007](../../decisions/0007-thread-external-wake.md)。

- `current_task_waker() -> Waker`：为当前线程或协程创建一个 Waker；线程没有 `poll(cx)`，Q-077 决定用这个接口取得 Waker。
- `park_current()`：当前线程以 `SchedAction::JustBlock` 进入停车状态，等待 Waker 唤醒；提前唤醒时不得丢失，线程返回后必须重新检查等待条件。
- Waker 是非拥有型句柄，不持有 Task 的强引用；外部等待队列必须保证任务在 Waker 使用期间有效，并在任务退出/队列销毁前注销 Waker。
- 同一阻塞周期只支持一个 Waker，或多个唤醒源需要额外的生命周期协议；当前实现仍遵循 `waker.rs` 的限制。
- Waker 的 `wake` 走既有状态转换：`Blocked -> Ready` 并入队；`Running -> SchedAction::Yield`，不保证立即抢占。

调度器必须保证：

- 恢复路径按 `context_type` 调用对应方法；K 固定 `Trap`；
- `restore_trap_context` 不切换地址空间、不设置当前栈；调用方先设置 `CURRENT_VSPACE`、`CURRENT_TASK`、`current_stack`；
- `set_wake_data` 只在目标地址空间由接收方调用；发送方不能调用目标 `Task`；
- `TaskState` 不再有 `Blocking`；OS 内部旧状态必须封装在 OS 侧，不能泄漏给调度器；
- `is_coroutine` 删除；`thread_entry`/`run_task` 使用 `context_type`。

## 3. `TrapInfo` 契约

| 契约 | 内容 |
|---|---|
| `from_task` | 入参是 trap 上下文的内核任务；K 与内核态被 trap 任务同类，不增加 K 特殊分支 |
| `handle` | `handle(task: Option<*const ()>, is_shadow: bool) -> isize`；简单 trap 可 inline 并返回 `0`（handler 负责唤醒）；耗时/阻塞/跨 vspace 创建子服务任务并返回 `1`（handler 不再唤醒，由子服务任务调用 `complete_trap(task, is_shadow)`）；失败返回 `-1`（handler 暂时 panic）；不能阻塞 handler |
| `complete_trap(task, is_shadow) -> bool` | 子服务任务完成 trap 后调用；`is_shadow=true` 只置 K `Ready`、不入队；`false` 置 `Ready` 并放回内核调度器；task/参数按本次完成发布转移所有权，调用后不得重复使用或重复调用；已 Exited/重复完成返回 `false` |
| `register_trap_handler(cpu_id, task) -> bool` | OS 创建每个 CPU 的 handler 并登记；调度器校验唯一，阻塞到对应 trap 队列；不在运行期动态创建 |
| 子服务任务 | 只处理一条 TrapInfo；不访问 `TrapWaitQueue`；可阻塞/中断；从创建起属于目标 vspace，不在任务内切换 vspace；可以从一个 vspace 中创建属于另一个 vspace 的子服务任务；不属于 handler 池；完成后调用 `complete_trap(task, is_shadow)` 发布 K/普通内核任务并释放自己 |
| 生命周期 | TrapInfo/关联任务/进程表项在完成前有效；`dealloc` 一次 |

## 4. `Context` 契约

| 契约 | 内容 |
|---|---|
| `into_user(ustack)` | 签名不变；语义改为进入 `uschedule` 第 1 步，不是 `run_task` |
| `into_user_context` | 删除；K 恢复改用 `Task::restore_trap_context` |
| `into_kernel` | 用户态调度器需要内核时进入 `trap_entry` 参数 2 → `kschedule` |
| 地址空间 | `run_shadow_task` 前由 `kschedule` 的 K `Ready` 分支切换 `CURRENT_VSPACE`；`restore_trap_context` 不切 |
| 栈 | `run_shadow_task` 设置 K 的 `current_stack`；用户栈由 K 的 trap 上下文恢复 |

## 5. `Irq` 契约

- `Irq::disable() -> usize`/`restore(usize)`；用户态 no-op，内核态架构实现；
- vtable 由用户/内核各自初始化；
- 共享代码不直接依赖 `kernel_guard`；
- OS 的 `Task::set/get_irq_state` 使用 `usize`；
- `resched` 调用点保持内核态关中断。

## 6. idle 契约

| 契约 | 内容 |
|---|---|
| 创建 | OS 使用 `api::idle_entry() -> !`（`pub extern "C"`，内含 `wfi` 循环）创建 pid=0 的 Task（同步入口，初始上下文为 `Thread`；不要求独立内核栈）；再调用 `register_idle_task(cpu_id, task) -> bool` 登记 |
| 存储 | 调度器保存 per-CPU idle 指针；只在内核设置（Q-069） |
| 选择 | K `Ready` 优先；K `Blocked`/`Running` 下无就绪/接收任务时选 idle；用户调度器空时 `into_kernel` 后选 idle |
| 队列 | idle 不进就绪/阻塞队列、不贡献优先级 |
| trap | idle 被中断时上下文保存在 idle 自身 TCB；`trap_entry` 对 K/idle 的 `Ready` 不放入就绪队列 |
| 栈 | idle 不要求独立内核栈；栈按实际入口和当前上下文管理；运行 idle 不清空/覆盖 K |

## 7. K 与 trap 入口契约

| 契约 | 内容 |
|---|---|
| K 存储 | OS 创建 per-CPU K，调用 `register_shadow_task(cpu_id, task) -> bool` 登记；调度器校验唯一并保存内核私有指针；`current_shadow_task() -> *mut ()` 只给 OS trap 入口取已登记指针，不放入 VVAR；重复/非法登记返回 `false` |
| 用户态发生的内核态 trap | OS 保存上下文到 K；`CURRENT_TASK=K`、K.pid=U.pid、K `Blocked`、`TrapItem(is_shadow=true)` |
| 内核态 trap | 保存到当前内核任务；`is_shadow=false`；不使用 K |
| 用户态中断 | `privilege == 1` 保持未实现 |
| trap 入口参数 | OS trap 入口先取得 trap 发生前的特权级：汇编入口只能从 trap 上下文的寄存器位取得（如 `sstatus.SPP`），Rust 入口可直接使用 `IN_KERNEL` 或等价上下文；据此分支，分支后再把 `IN_KERNEL` 设为 true。不需要新增 `from_user` 参数 |
| K 恢复 | K `Ready` 时 `kschedule` 切地址空间，`run_shadow_task` 设 `CURRENT_TASK=U` 后 `K.restore_trap_context()` |
| 跨核 | 先写结果/Ready，不主动 IPI；目标核由时钟中断唤醒 |

## 8. 接收队列、唤醒与进程选择

| 契约 | 内容 |
|---|---|
| VVAR 布局 | 独立 `RECEIVE_QUEUES` 按 pid 索引；容量默认 16；满时插入返回失败；`VvarData` 大小/映射 |
| 优先级 | 每队列一个优先级字段；发送方按进程约定传入；搬空后重置最低；进程/全局优先级合并各核 |
| 数据 | 接收方搬运时 `Task::set_wake_data(u64)` 写 TCB；发送方不访问 TCB |
| 旧 wake | `wake`/`wake_all`/`wake_task` 签名不变；只唤醒同进程用户任务/内核任务 |
| 跨进程 | 新接收队列接口；不直接 `push_task` 目标进程 |
| 生命周期 | 队列与进程同生命周期；`process_drop` 前队列为空/无残留引用 |

## 9. 状态、action 与任务选择

- `TaskState` 只暴露 `Ready`/`Running`/`Blocked`/`Exited`；
- `SchedAction` 表达 `Yield`/`Block(id)`/`JustBlock`/`Exit`；`JustBlock` 可用于线程外部停车（`park_current`）和协程 `Pending`；
- `push_prev_task` 中 `Blocked` 带 `block_queue_id` 时在锁内先降信号量再判断；K/idle 不入队；
- `kschedule`/`uschedule` 的任务来源只有就绪队列；接收队列由 `uschedule` 第 1 步搬运；
- 优先级不是 per-CPU；每进程一个综合值，合并各核最高优先级；idle 不贡献。

## 10. 验证分工

### vsched2 负责

- 接口/ABI/vtable/编译期契约；
- B4 的库内场景走查与外部 OS 测例设计；
- 影子任务、idle、接收队列、优先级、状态机的内部不变量；
- 生成物/符号检查。

### async-os 负责

- 真实 trap/用户进程/地址空间/QEMU 上的测试；
- Task/TrapInfo/Context/Stack/IRQ 的 OS 实现；
- K/idle 的创建、用户态 vtable、用户调度器；
- 现有 app 回归与新增 OS 测例。

两边共享场景名和通过标准，但 **不共享提交/计划步骤**。vsched2 的 C 切片不能把 OS 代码改动混入；OS 适配应单独排期，并以某个明确的 vsched2 接口版本为前置。

## 11. 当前未决/风险

1. 用户态 vtable/Context 还没有实现；`ContextImpl::into_kernel` 在 kernel panic，用户调度器无法进入内核。
2. `Task` 的 `context_type` 与 OS 内部 `CtxType`（Thread/Interrupt）不是一一对应，需要明确的映射（Coroutine=无 stack ctx，Trap=Interrupt）。
3. `is_kernel` 目前在 OS 恒为 true；K、idle、用户任务需要可靠区分。
4. `TrapInfo::handle` 的 async 子服务任务与 TrapInfo 生命周期需要 OS 侧所有权设计；调度器只保证“handle 不阻塞”的契约。
5. 用户态 `StackHandler`/VVAR 映射大小、接收队列容量（约 70–100 KiB）需要实际映射验证。

## 相关文档

- [async-os 现状](../../../../async-os/docs/analysis/os-adaptation/current-state.md)
- [async-os 改动清单](../../../../async-os/docs/analysis/os-adaptation/required-changes.md)
- [async-os 测试计划](../../../../async-os/docs/analysis/os-adaptation/test-plan.md)
- [B1 路径映射](b1-path-mapping.md)
- [B2 接口变更表](b2-interface-changes.md)
- [B3 改动清单](b3-change-inventory.md)
- [B4 验证方案](b4-validation.md)

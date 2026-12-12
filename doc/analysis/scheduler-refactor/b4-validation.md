---
status: concluded
applies_to:
  - src/main_loop.rs
  - src/interface.rs
  - src/schedule
  - src/stack
  - src/api.rs
---

# B4：验证方案

> 仓库内没有自动测试；验证以“编译 + 场景走查 + 外部 OS 测例”为主。本文按 B3 的分组给出场景，不写具体测试代码；C 阶段每个切片从本文取对应行。

## 问题与方法

**问题**：调度循环/trap/栈的很多行为无法在仓库内用单元测试覆盖，需要明确哪些场景必须走查、哪些必须由外部 OS 测例验证，以及构建矩阵。

**方法**：

- 每个 B3 分组至少给一个“正常路径”和一个“边界/竞态路径”。
- 标注验证方式：`走查`（人工按代码路径检查）、`外部测例`（OS 侧运行）、`编译`（只需通过构建）。
- 不把“未来性能测试”列入；性能测试由用户执行。

## 构建矩阵

| 维度 | 取值 | 说明 |
|---|---|---|
| 架构 | riscv64（主）、x86_64（如构建链可用） | `src/arch/riscv.rs` 与 `src/arch/x86.rs` 的入口协议不同，至少主架构必须过。 |
| `CPU_NUM` | 1、4 | 单核验证栈/调度简化路径；4 核验证 per-CPU 队列、栈池、K、handler 迁移。 |
| feature | `vdso_only` | 当前调度循环代码在 `vdso_only` 下编译；无该 feature 时只检查接口/数据结构仍可编译。 |
| 构建入口 | `cd ../vdso_builder && CPU_NUM=4 cargo run` | 见 [编译命令](../../编译命令.md)；单核用 `CPU_NUM=1`。 |
| 外部 OS | 使用当前 vDSO 的 OS 测例 | trap/线程/协程/阻塞唤醒/IPC 至少各一条。 |

**通过标准**：构建无错误；场景走查记录“步骤/期望/实际”；外部测例无 panic、无任务重复入队、无地址空间错误。

## 场景表

### G1 IRQ

| 场景 | 步骤 | 期望 | 方式 |
|---|---|---|---|
| 用户态 no-op | 用户态调用 `Irq::disable`，检查生成的代码路径 | 不执行 `csr`/`cli`/`sti` 等特权指令；`restore` 不报错 | 反汇编/走查 + 外部测例 |
| 内核态保存/恢复 | 内核态开中断 → `disable` → 嵌套 `disable` → 逐层 `restore` | 每层恢复到自己保存的状态；最外层恢复为开中断 | 走查 |
| 任务上下文 | 任务保存 `usize` IRQ state，恢复后检查 | 与保存前一致；用户态/内核态不混用状态 | 走查 |
| 共享代码替换 | 搜索 `api.rs`/`main_loop.rs`/`trap_wait_queue.rs` | 不再直接使用 `kernel_guard::IrqSave` | 编译 + 走查 |

### G2 Task/TrapInfo 接口

| 场景 | 步骤 | 期望 | 方式 |
|---|---|---|---|
| `Blocking` 删除 | 搜索 `TaskState::Blocking` 及设置点 | 状态机只有 `Ready/Running/Blocked/Exited`；OS 适配同步 | 编译 + 走查 |
| `context_type` 取代 `is_coroutine` | 搜索 `is_coroutine`；线程/协程/trap 任务各检查一次 | `context_type()` 返回 `Thread`/`Coroutine`/`Trap`；旧 `is_coroutine` 不再使用 | 编译 + 走查 |
| 状态/action 同步 | 搜索 `state`/`set_state`/`set_action` 调用点 | 共享/跨核路径持有 `state_lock`；当前任务例外路径明确所有权；无裸读改写 | 走查/审计 |
| 线程 Waker/park | 线程调用 `current_task_waker`，外部队列保存 Waker；调用 `park_current` 后 `wake` | 线程 `Blocked` 后被唤醒；提前唤醒不丢失；不进入 block queue | 外部测例/走查 |
| 恢复接口拆分 | 线程任务用 `restore_thread_context`，trap 任务用 `restore_trap_context` | 线程同特权级恢复；trap 执行 `sret`，按保存上下文决定特权级；`context_type` 选择正确 | 走查 + 外部测例 |
| 唤醒数据 | 接收方搬运时调用 `set_wake_data(u64)`，目标任务读取 | 读到同一 `u64`；无 torn write | 外部测例 |
| `register_shadow_task` | OS 初始化时每 CPU 登记一次 | 每 CPU 唯一；重复/非法登记返回 `false`；`current_shadow_task()` 返回该指针 | 走查 |
| `from_task(K)` | 用户态发生的内核态 trap 传入 K；内核态被 trap 传入当前内核任务 | 两者都是 trap 上下文的内核态任务；`from_task` 不需要为 K 增加特殊分支 | 走查 |
| `register_trap_handler(cpu_id, task) -> bool` | OS 初始化时每 CPU 登记一次 | handler 数量 = CPU 数；重复登记/缺失登记可检测；不再动态增长 | 走查 |

### G3 事件源删除

| 场景 | 步骤 | 期望 | 方式 |
|---|---|---|---|
| 就绪队列直接调度 | 放入两个不同优先级任务，`pop_task` | 取最高优先级；同优先级 FIFO | 走查 + 外部测例 |
| 移出 trap 队列 | 检查 `Scheduler` 字段 | 删除 `sources` 数组；`Scheduler` 只保留 `ReadyQueue`；per-CPU `TrapWaitQueue` 位于内核私有状态 | 编译 + 走查 |
| trap handler 唤醒 | trap 入队后 handler 被放入就绪队列 | 调度器只从就绪队列取任务，不查询事件源数组 | 走查 |
| 用户初始化 | 调用 `user_init` | 不再初始化 `sources`；无空指针 vtable | 编译 + 走查 |

### G4 栈池（用户 + 内核）

| 场景 | 步骤 | 期望 | 方式 |
|---|---|---|---|
| 单核线程切换 | 线程 A → 线程 B | 各自栈正确；调度器不需要空栈 | 走查 + 外部测例 |
| 多核线程切换 | 两核同时切换线程 | 每 CPU 只操作自己的栈池/锁；无共享锁竞争 | 走查 |
| 协程切换 | 协程 `poll` 返回 `Pending` | 调度器栈/协程栈切换正确 | 外部测例 |
| 删除跨 CPU 检查 | 搜索 `set_current_stack` | 不再检查其它 CPU 的 current_stack；per-CPU 隔离保证不复用 | 编译 + 走查 |
| 用户态 `StackHandler` | 调度模块进入用户态前取栈 | 仍通过用户态 `StackHandler`/`get_user_data` 取用户栈，按 per-CPU 获取 | 走查 |
| 内核栈池 per-CPU | 内核任务切换/中断路径 | 每 CPU 只操作自己的内核栈池/锁；`KERNEL_STACKS` 不再是 VVAR 共享数据 | 走查 |
| 内核私有数据 | 初始化后搜索 `KERNEL_SCHEDULER`/`KERNEL_STACKS` | VVAR 中不再有这两个槽；内核态直接访问私有数据 | 编译 + 走查 |

### G5 接收队列

| 场景 | 步骤 | 期望 | 方式 |
|---|---|---|---|
| 一对一（未阻塞） | 发送方写任务 + `u64`，目标任务尚未阻塞 | 只把 action 改为 `Yield`；不误入就绪队列 | 外部测例 |
| 一对一（已阻塞） | 目标任务已阻塞，发送方写入 | 目标 `uschedule` 搬运：写 TCB、置 `Ready`、入就绪队列 | 外部测例 |
| 批处理 | 共享阻塞队列信号量 + 接收队列 | 信号量语义正确；唤醒后任务进接收队列，再由目标搬运 | 外部测例 |
| 无在线任务 | 目标进程没有就绪/运行任务，接收队列非空 | 内核按接收队列优先级选目标进程；目标 `uschedule` 搬运 | 走查 + 外部测例 |
| 优先级重置 | 接收队列搬空 | 接收队列优先级重置为最低 | 走查 |
| 数据所有权 | 发送方写入后释放消息 | 接收方搬运/任务读取期间数据有效；无 use-after-free | 外部测例 |
| 队列满 | 填满接收队列 | 插入接口返回失败；不 panic、不静默丢弃 | 走查 |
| 发送方优先级来源 | 发送方按进程约定传入优先级 | 调度模块不推导/不解析消息；接收队列按传入值更新 | 走查 |
| 队列布局/容量 | 初始化 `PROCESS_NUM` 条队列，填满一条 | 独立数组按 pid 索引；容量默认 16；任务指针/数据可被目标 `uschedule` 搬运 | 走查 |
| 安全边界 | 其它进程写入目标队列 | 只能写任务指针 + 数据；不能解引用目标 `Task`；VVAR 无硬件隔离，按受信进程模型 | 走查 |
| 同进程 wake | 调用 `wake`/`wake_task` | 只唤醒同进程用户任务（用户态）或内核任务（内核态）；不改签名 | 走查 + 外部测例 |
| 跨进程 wake | 调用接收队列新接口 | 不再直接推目标就绪队列；满时返回失败 | 走查 + 外部测例 |

### G6 影子任务 K

> C6 单切片只验证 K 创建/登记、保存和入口；下表的 trap 处理/恢复端到端场景在 C7 后执行（Q-073）。

| 场景 | 步骤 | 期望 | 方式 |
|---|---|---|---|
| 用户态发生的内核态 trap | U 在用户态运行 → trap 进入内核 → K 保存上下文 | K 保存用户 trap 上下文；`CURRENT_TASK=K`，`K.pid=U.pid`；U 不在队列 | 外部测例 |
| 用户态中断（privilege=1） | 触发用户态处理的中断 | 仍保持未实现；不被误当作 K 路径 | 走查 |
| 用户任务在调度器内被中断 | U 在 `uschedule` 中保存状态/上下文时 trap | 内核只改 K；用户调度器状态不被覆盖；不重复入队 | 走查 + 外部测例 |
| handler 未完成 | K `Blocked`，内核调度器选择 | 只选内核任务，不返回用户态 | 走查 |
| 嵌套/再次 trap | K 恢复前又发生 trap | 同核不出现第二个 K；旧 K 不被覆盖；新 trap 排队 | 走查 |
| 跨 CPU 完成 + 目标睡眠 | handler 在另一 CPU 完成，目标核处于 idle/WFI | 目标 K 由指针确定；不主动通知；目标核由时钟中断唤醒后检查并恢复 K（Q-066） | 走查 + 外部测例 |
| K 生命周期 | 多轮 trap | K TCB 复用；每轮从 `Blocked` 开始；不进入就绪队列 | 走查 |
| K 获取接口 | OS trap 入口调用 `current_shadow_task()` 后保存上下文 | 返回当前 CPU 的 K；用户态不可调用；不经过 VVAR | 走查 |
| K 恢复接口 | K `Ready` 后由 `kschedule` 切换地址空间，`run_shadow_task` 调 `K.restore_trap_context()` | 地址空间为 K.pid；`CURRENT_TASK=U`；执行 `sret` 返回用户；不调用 `restore_thread_context` | 走查 + 外部测例 |

> C3–C6 中间态不要求 OS handler 测例；`new_handler` 可为空实现/占位；handler/trap 端到端验证在 G7/C7/S2（Q-073）。

### G7 trap 队列与 handler

| 场景 | 步骤 | 期望 | 方式 |
|---|---|---|---|
| 队列空 | handler 循环，队列为空 | handler 阻塞在队列上；不忙等 | 走查 |
| 队列非空 | 入队一个 trap | 唤醒对应 CPU 的 handler；handler 取走并处理 | 走查 |
| 每 CPU 一个 handler | `CPU_NUM=4` 初始化 | 4 个 handler；每个固定队列 cpuid；不新建 | 走查 |
| handler 不阻塞 | handler 处理普通 trap | 只允许阻塞在“等待 trap 队列”；不在 TrapInfo 处理中阻塞 | 走查 |
| handle 返回 0 | 简单 trap 内联 | handler 唤醒原任务；`handle` 返回 0 | 走查 + 外部测例 |
| handle 返回 1 | 耗时/阻塞/跨 vspace | handler 不唤醒，子服务任务负责；`handle` 返回 1 | 走查 + 外部测例 |
| handle 返回 -1 | 处理失败 | handler 暂时 panic；后续再补处理 | 走查 |
| 子服务任务：耗时 | 耗时 trap | handler 创建一条只处理该 TrapInfo 的任务；该任务不访问 TrapWaitQueue | 走查 + 外部测例 |
| 子服务任务：阻塞 | 可能阻塞的 trap | 同上；子服务任务可以阻塞，不受 handler 不阻塞限制 | 走查 + 外部测例 |
| 子服务任务：跨 vspace | K.pid != `CURRENT_VSPACE` | handler 创建属于目标 vspace 的子服务任务（创建动作可以发生在另一个 vspace）；handler 不切换 vspace；子服务任务全程在该 vspace 运行，不在任务内切换 vspace | 走查 + 外部测例 |
| 子服务任务生命周期 | 任务完成 | 只处理一条 TrapInfo；完成后释放/唤醒原任务；不回到 handler 队列 | 走查 |
| 子服务任务完成发布 | 调用 `complete_trap(task, is_shadow)` | K 只置 Ready、不入队；普通内核任务置 Ready 并入队；重复调用返回 false | 走查 + 外部测例 |
| 中断/普通内核任务 | `is_shadow=false` | 任意 vspace 处理；不要求切换 | 走查 |
| TrapInfo 生命周期 | 处理过程中任务/进程表项 | 处理完成前有效；完成后 `dealloc` 一次 | 走查 |
| 队列满 | 填满 `TRAP_WAIT_QUEUE_SIZE` | panic（Q-057） | 走查 |

### G8 `kschedule`/`uschedule`、优先级与 `Context`

| 场景 | 步骤 | 期望 | 方式 |
|---|---|---|---|
| K `Ready` | `kschedule` 读 K | 按 K.pid 切换地址空间并更新 `CURRENT_VSPACE`；直接 `run_shadow_task` | 走查 |
| K `Blocked` | `kschedule` 读 K | 只选内核任务；不进入用户态 | 走查 |
| 无 K | `kschedule` 正常选择 | 内核任务或 `into_user`；`CURRENT_VSPACE` 只在此时更新 | 走查 |
| 当前进程 ≤ 全局 | `kschedule` 比较 | 选内核任务 | 走查 |
| 当前进程 > 全局 | `kschedule` 比较 | `into_user` 进入 `uschedule` 第 1 步 | 走查 |
| 任务来源 | 检查 `pop_task` | 只从就绪队列取任务；不再遍历事件源 | 编译 + 走查 |
| kschedule 进入 uschedule | 从 `kschedule` 进入 `uschedule` | 仍从第 1 步逐项搬运接收队列，再选择任务；不跳过搬运（Q-067） | 走查 + 外部测例 |
| 优先级合并 | `CPU_NUM=4`，各核更新最高优先级 | 每个进程一个综合值；合并各核心最高优先级；不是 per-CPU 数组 | 走查 |
| 优先级时机 | `kschedule`/`uschedule` 更新点 | `kschedule` 在进程选择阶段；`uschedule` 在任务选择阶段 | 走查 |
| trap 入口直接 `kschedule` | 同步 trap 与内核中断各触发一次 | 不再调用 `push_prev_task`；中断任务在就绪队列；无重复入队 | 走查 + 外部测例 |
| 内核任务被 trap 恢复 | 内核任务 trap → handler → 再次被选中 | `context_type() == ContextType::Trap` 时用 `restore_trap_context`；返回内核特权级 | 走查 + 外部测例 |
| `into_user` | `kschedule` 选用户进程后调用 | 进入 `uschedule` 第 1 步；不是 `run_task` | 走查 + 外部测例 |
| `into_kernel` | 用户调度器需要内核 | 进入 `trap_entry` 参数 2 → `kschedule` | 走查 |
| 删除 `into_user_context` | 搜索 trait/实现/调用点 | 不存在；K 改用 `restore_trap_context`；OS 不再实现 | 编译 + 走查 |
| 删除 `utok_schedule`/`krun_utask` | 搜索汇编标签/Rust 函数 | 不存在；`raw_*` 跳转表同步 | 编译 + 走查 |
| 汇编返回值 | `raw_kschedule`/`raw_uschedule` | 只返回设计规定的跳转目标；无旧 `krun_utask` 分支 | 走查 |

### G9 空闲等待与 idle

| 场景 | 步骤 | 期望 | 方式 |
|---|---|---|---|
| idle 入口/登记 | OS 调用 `api::idle_entry()` 创建 Task，再通过 `register_idle_task(cpu_id, task)` 登记 | 每 CPU 一个内核 idle 任务，pid=0，不要求独立内核栈；调度器保存指针 | 走查 |
| 无任务 | 就绪队列、接收队列都取不到任务 | 内核调度器选 idle；idle 循环 WFI；调度器不自建等待上下文 | 走查 |
| K Ready 优先 | K Ready 且无就绪任务 | 先恢复 K，不进入 idle | 走查 |
| 用户调度器空 | `uschedule` 无本进程任务 | `into_kernel`，由 `kschedule` 选 idle；不在用户态运行 idle | 走查 |
| idle 被中断 | idle 运行中发生内核态中断 | 上下文保存在 idle 自身 TCB（非 K）；状态 Ready 但不放回就绪队列；handler 后重新选 idle | 走查 + 外部测例 |
| K/idle Ready 不入队 | `trap_entry` 参数 1 且当前为 K/idle | 不放入就绪队列；其它任务照常放入 | 走查 |
| 时钟中断唤醒 | 空闲时来时钟中断 | idle 任务被唤醒；重新检查调度器 | 走查 + 外部测例 |
| 删除等待上下文 | 搜索 `SCHEDULER_WAIT_CONTEXT` | 调度器不再使用；初始化不创建；idle 由 OS 创建并登记 | 编译 + 走查 |

### G10 初始化/生命周期

| 场景 | 步骤 | 期望 | 方式 |
|---|---|---|---|
| 主核初始化 | `kernel_init_main` | 创建 K、handler、栈池；登记 idle；不创建等待上下文 | 走查 |
| 副核初始化 | `kernel_init_secondary` | 每个副核有自己的 K/handler/栈池/idle；不重复初始化调度器 | 走查 |
| 进程初始化 | `process_init` | 接收队列清零；用户栈池 per-CPU；内核栈池由内核初始化按 per-CPU 私有数据建立；调度器可接收任务 | 走查 |
| `user_init` | 事件源删除后 | 不再初始化 `sources`；无空 vtable | 编译 + 走查 |
| `process_drop` | 无任务/无接收队列条目时销毁 | 进程表项最后释放；无悬挂指针 | 走查 |

## 外部 OS 测例清单

> 这些测例在 async-os 仓执行；OS 侧现状、入口和新增测例见 [async-os 测试计划](../../../../async-os/docs/analysis/os-adaptation/test-plan.md) 与 [OS 改动清单](../../../../async-os/docs/analysis/os-adaptation/required-changes.md)。本节只列 vsched2 期望覆盖的场景。

| 测例 | 覆盖 | 期望 |
|---|---|---|
| 线程 yield/exit | `thread_entry`、`run_task`、`push_prev_task` | 任务正常让出/退出；无重复入队 |
| 协程 yield/block | `run_coroutine`、阻塞队列 | `Pending` 状态/action 正确；唤醒后能继续 |
| 用户 trap | 用户 trap 入口、K、handler、`run_shadow_task` | 系统调用/异常返回后用户任务继续 |
| 跨进程唤醒 | 接收队列、优先级、`uschedule` 搬运 | 目标任务被唤醒；数据 `u64` 正确 |
| 多核负载 | per-CPU K/handler/栈池、进程选择 | 无跨 CPU 栈复用；无 handler 队列错配 |
| 空闲/唤醒 | idle 任务、时钟中断 | 空闲不丢唤醒；无忙等；K/idle 不重复入队 |

## 不能自动验证的部分

- **K 与用户调度器的交错**：需要在用户调度器保存状态/上下文的过程中触发 trap，仓库内无法构造；必须走查 + OS 侧注入。
- **跨 vspace handler**：需要两个地址空间和跨地址空间 trap；只能 OS 测例。
- **接收队列的无在线任务路径**：需要进程没有在线任务但接收队列非空；只能 OS 测例。
- **栈池 per-CPU 同步**：多核竞争窗口很短；走查锁/所有权，外部测例做压力验证。

## 结论

- G1/G3/G4 可以在较早阶段独立编译和走查；G2/G5/G6 需要 OS 侧配合；G7/G8/G9/G10 是集成验证。
- 每个分组至少有一个场景能证明“目标设计与现行实现的差异已被消除”，而不是只证明“代码能跑”。
- 验证记录应写清构建命令、`CPU_NUM`、架构、外部测例名称和实际结果；仓库内没有自动测试，不能只写“编译通过”。

## 相关文档

- [B1：路径映射](b1-path-mapping.md)
- [B2：接口变更表](b2-interface-changes.md)
- [B3：改动清单与依赖](b3-change-inventory.md)
- [编译命令](../../编译命令.md)

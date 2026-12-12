---
status: decided
applies_to:
  - src/main_loop.rs
  - src/interface.rs
  - src/current.rs
  - src/schedule
  - src/stack
---

# 调度循环与路径

> 阶段 A2 的目标设计，不是当前代码。本文按节点 D-004（影子任务）和 Q-049（直接恢复 per-CPU K）重写；最新图见 [调度循环设计图索引](README.md)，与现行实现的差异见 [阶段 B 分析](../../analysis/scheduler-refactor/README.md)。idle 的选择规则见本文 `kschedule`/`uschedule` 与 [同步、中断与 idle](../concurrency-and-idle.md)。

## 问题/目标/非目标

**问题**：调度循环要在内核/用户、内核态/用户态、不同地址空间和不同上下文类型之间切换。每一步由谁保存、由谁选择、由谁恢复必须明确，否则内核可能替用户调度器选任务，或扩大 VVAR 之外的跨边界访问。

**目标**：

- 覆盖用户任务被 trap、用户任务主动让权、内核任务被 trap、内核/用户调度切换；
- 用户任务被中断时使用内核影子任务 K 保存上下文，handler 完成后直接恢复 K；
- 任务选择在当前地址空间与特权级的调度器；
- VVAR 只共享最高优先级，进程选择在内核，用户只做是否陷入内核（即切换进程或运行内核态任务）的判断；
- 把 IRQ 状态、上下文和栈的保存/恢复边界写清楚。

**非目标**：不展开 trap 原因对应的业务处理；不设计无锁化；不修改代码；不重复 `kernel-shadow-task.md` 的状态机细节。

## 模型

![简略调度循环](任务切换模型-全局简化图（0003新版）.png)

- **进程选择**：内核根据进程的接收队列/就绪队列优先级选择进程或地址空间。
- **用户任务选择**：用户调度器只在本进程内选择任务；这不是进程选择。
- **内核任务选择**：内核调度器选择内核任务。
- **用户任务被 trap**：上下文保存到内核影子任务 K；K 属于内核调度器，所有权在内核 per-CPU 区域；用户任务的身份不变。
- **内核任务被 trap**：上下文直接记录在当前内核任务中；不使用影子任务（Q-051）。
- **上下文类型**：线程、协程、trap 上下文；具体恢复由 `run_task`/`run_shadow_task` 负责。
- **特权级方向**：
  - 内核→用户：内核选进程/地址空间 → `into_user` → 用户调度器选任务；
  - 用户→内核：用户调度器判断需要进入内核时，经 `into_kernel` 进入内核调度器。

## 规则与不变量

- **I-01 用户任务归属**：用户任务被中断后由 K 保存上下文；K 在内核调度器，不在用户调度器，也不在就绪队列。
- **I-02 进程/任务选择分离**：进程选择在内核，用户只做是否陷入内核的判断；任务选择在当前地址空间与特权级的调度器；内核不替用户调度器选用户任务。
- **I-03 优先级共享**：VVAR 只共享最高优先级；进程私有优先级不放进 VVAR。Q-038 已关闭。
- **I-04 Trap 入口**：trap 入口保存上下文、做最小分类、入队 TrapInfo、唤醒 `trap_handler`；handler 是独立任务，不合并进调度器。
- **I-05 K 的恢复**：handler 完成后直接恢复 K（Q-049）；恢复时由 `run_shadow_task` 设置 `CURRENT_TASK = U` 并恢复用户上下文。
- **I-06 上下文与栈**：线程/协程由 `run_task` 恢复；K 的用户上下文由 `run_shadow_task` 恢复；栈同步沿用 Q-016 的临时设计：多核情况下 `thread_entry` 进入调度器时切换到空栈。
- **I-07 进程切换行为**：切换进程并运行用户任务时，内核先选进程/地址空间；进入用户态后再由用户调度器选任务。

## 关键函数职责与时序

约定：以下时序中，步骤以分号结尾代表需要继续向下执行；以冒号结尾代表进行分支判断；以句号结尾代表执行到此步停止。

### [trap入口（OS 约定）](任务切换模型-trap入口（0003新版）.png)

**职责**：保存 trap 上下文、判断入口类型，转到 `trap_entry`。

**时序**：

1. 硬件关中断，保存 trap 原因，切换到 trap_vector；
2. 切换到预保存栈，保存必要寄存器；
3. 判断 `into_kernel` 入口、用户态入口、内核态入口，选择传给 `trap_entry` 的参数（2/1/0）；
   1. 用户态发生的内核态 trap 入口（不是 `privilege == 1` 的用户态中断）：通过 `current_shadow_task()` 取得当前核心的影子任务 K，把 trap 上下文保存到 K；
   2. 内核态入口：把 trap 上下文保存到 `CURRENT_TASK`；
4. 进入 `trap_entry`。

### [线程入口（OS 约定）](../task-model/任务及其状态变化流程图（新版，方案2）.png)

**职责**：设置线程的 `SchedAction`，关中断，保存线程上下文，转到 `thread_entry`。

**时序**：

1. 设置 `SchedAction`（`Yield`/`Block`/`Exit` 等）；
2. 保存中断状态，关中断；
3. 保存线程上下文；
4. 进入 `thread_entry`。

### [协程入口（OS 约定）](../task-model/任务及其状态变化流程图（新版，方案2）.png)

**职责**：设置协程的 `SchedAction`，保存协程上下文并返回调度器。

**时序**：

1. 设置 `SchedAction`；
2. 协程返回，即保存协程上下文并返回调度器。

协程入口与线程入口在关中断时机上有区别：

- 线程在调度循环外关中断：线程的上下文保存过程需要关中断以避免上下文覆盖，而协程则没有此限制；
- 协程在调度循环中关中断：协程可能由外部实现的Future而非调度API中的Future返回，这些Future不一定在返回前关中断。

### [`trap_entry`](任务切换模型-trap_entry（0003新版）.png)

**职责**：保存 trap 上下文；若从用户态进入，则设置 K 为当前任务；入队 `TrapInfo`；唤醒 `trap_handler`；进入 `push_prev_task`/`kschedule`。

**时序**：

1. 设置 `current_stack` 为当前栈，分配新的预保存栈；
2. OS trap 入口先取得 trap 发生前的特权级：汇编入口只能从 trap 上下文的寄存器位取得（如 `sstatus.SPP`），Rust 入口可直接使用 `IN_KERNEL` 或等价上下文；据此解析参数（0/1/2）并分支，分支处理后再把 `IN_KERNEL` 设为 true；
   1. 参数为2：进入`kschedule`。
   2. 参数为0或1 && `IN_KERNEL == false`：`CURRENT_TASK = K`，设置 K 的 pid/地址空间，`IN_KERNEL = true`，`CURRENT_TASK`状态设为`Blocked`，把任务和 `TrapInfo` （`is_shadow = true`）加入 trap 处理队列；
   3. 参数为0 && `IN_KERNEL == true`：`CURRENT_TASK`状态设为`Blocked`，把任务和 `TrapInfo` （`is_shadow = false`）加入 trap 处理队列；
   4. 参数为1 && `IN_KERNEL == true`：`CURRENT_TASK`状态设为`Ready`，把 `TrapInfo` （`is_shadow = false`）加入 trap 处理队列；若 `CURRENT_TASK` 是 K 或 idle，则不放入就绪队列，否则把任务放入就绪队列；
3. 若 `trap_handler` 阻塞：设置其 pid 为 `CURRENT_VSPACE`，唤醒该 handler；
4. 进入 `kschedule`。

### [`push_prev_task`](任务切换模型-push_prev_task（0003新版）.png)

**职责**：根据上一任务的 `TaskState` 放入就绪/阻塞队列，或释放任务。

**时序**：

1. 读取 `TaskState`（`Ready`/`Blocked`/`Exited`/其它），若为 `Blocked` 则还需判断是否带`block_queue_id`：
   1. `Ready`：放入对应就绪队列；
   2. `Blocked` && 带 `block_queue_id`：在队列锁的临界区中，先把阻塞队列信号量降低1，再根据降低前的信号量判断：
      1. 信号量≤0：放入阻塞队列，退出临界区；
      2. 信号量>0：退出临界区，设置`TaskState`为`Ready`，放入就绪队列；
   3. `Blocked` && 不带 `block_queue_id`：本步骤无操作；
   4. `Exited`：释放任务；
   5. 其它状态：报错退出。
2. 按 `IN_KERNEL` 选择进入`kschedule`或`uschedule`。K 和 idle 不进入本函数对应的就绪队列；`trap_entry` 已对它们做特殊处理。

### [`kschedule`](任务切换模型-kschedule（0003新版）.png)

**职责**：进程选择 + 内核任务选择；根据 K 的 `TaskState` 决定恢复 K、只选内核任务或正常调度。

**时序**：

1. 合并各核心的 `highest_prio`，更新内核调度器最高优先级（每个进程一个值，不是 per-CPU 数组）；
2. 读取 K 的 `TaskState`：
   1. `Ready`：按 K 的 pid 切换地址空间并更新 `CURRENT_VSPACE`（与内核任务选择后的地址空间切换对应），设置 `CURRENT_TASK` 为影子任务，跳转 `run_shadow_task`。
   2. `Blocked`：跳过进程选择，只在内核调度器取出最高优先级任务；若没有内核任务，取本 CPU 的 idle 任务。按需切换地址空间并更新`CURRENT_VSPACE`，设置 `CURRENT_TASK`，跳转`run_task`。
   3. `Running`（无 K）：比较当前最高优先级与其它进程最高优先级（数值越小越高），选择进程/地址空间；
      1. 当前 **≤** 全局（选中内核）：在内核调度器取出最高优先级任务；若内核调度器也没有任务，则取本 CPU 的 idle 任务。按需切换地址空间并更新`CURRENT_VSPACE`，设置 `CURRENT_TASK`，跳转`run_task`。
      2. 当前 **>** 全局（选中用户进程）：更新 `CURRENT_VSPACE`，调度器若使用空栈则回收栈，按需切换地址空间，`into_user`，进入 `uschedule`；若用户进程取不到任务，返回内核后由内核调度器选择 idle。

### [`uschedule`](任务切换模型-uschedule（0003新版）.png)

**职责**：迁移接收队列任务，更新进程优先级，选择本进程任务；判断是否需要 `into_kernel` 或 `run_task`。

**时序**：

1. 从接收队列中取出每个任务，并各自执行如下操作：
   1. 通过`Task`接口将唤醒消息写入其TCB；
   2. 在任务状态锁中，判断任务状态并执行后续操作：
      1. `Blocked`：设置状态为`Ready`；
      2. `Running`：设置`SchedAction`为`Yield`；
   3. 若第2步取到的状态为`Blocked`，将任务放入就绪队列；
2. 把接收队列优先级设为最低；
3. 更新进程调度器最高优先级；
4. 若为从`kschedule`中进入，则跳转到第6步。
5. 比较当前最高优先级与全局最高优先级（数值越小越高）：
   1. 当前 **>** 全局（需要进入内核）：调度器若使用空栈则回收栈，`into_kernel`进入内核。
   2. 当前 **≤** 全局（不需进入内核）：本步骤无操作；
6. 在进程调度器取出最高优先级任务，若新优先级低于全局则更新全局；
7. 设置 `CURRENT_TASK`；
8. 按需回收/复用调度器栈；
9. 若本进程就绪队列/接收队列都取不到任务：不直接运行 idle，`into_kernel` 回到内核，由 `kschedule` 选择 idle；否则进入 `run_task`。

`kschedule`与`uschedule`更新全局优先级的时机不同：

- `kschedule`：在**进程选择**阶段更新，因为其可以访问所有进程的就绪队列与接收队列，因此可以无条件更新最高优先级，并基于更新后的优先级做出更准确的进程选择决策；
- `uschedule`：在**任务选择**阶段更新，因为其更新过程为“若当前进程优先级数值小于全局优先级，更新全局优先级”，如果在进程选择阶段更新，则任务选择阶段又会将当前进程的最高优先级任务取出，导致之前更新的优先级过时。

`kschedule`通过`into_user`进入用户态的`uschedule`函数的进入位置为第1步。

### [`run_task`](任务切换模型-run_task（0003新版）.png)

**职责**：切换/回收/复用栈，恢复中断状态，运行线程或协程；协程返回时按 `SchedAction` 设置 `TaskState` 并交给 `push_prev_task`。

**时序**：

1. 按 `Task::context_type()` 分支：
   1. `Thread`/`Trap`：若调度器运行在空栈，则回收栈，设置 `current_stack` 为任务栈；
   2. `Coroutine`：若调度器运行在非空栈，则切换到空栈，设置 `current_stack` 为调度器栈；
2. 设置`TaskState` 为 `Running`；
3. `Thread`/`Trap`：若在内核态则恢复中断状态；`Trap` 用 `restore_trap_context()`，`Thread` 用 `restore_thread_context()`。
4. 协程：恢复中断状态，调用 `poll` 运行；
5. 协程返回后保存中断状态并关中断，设置`SchedAction`为`JustBlock`，根据原 `SchedAction`与返回值判断：
   1. 返回值为`Ready`：设置返回值，状态设为`Exited`；
   2. 返回值为`Pending` && `Action == Exit`：状态设为`Exited`；
   3. 返回值为`Pending` && `Action == Yield`：状态设为`Ready`
   4. 返回值为`Pending` && `Action == Block`：状态设为`Blocked`，且在调用`push_prev_task`时传入阻塞队列id；
   5. 返回值为`Pending` && `Action == JustBlock`：状态设为`Blocked`；
   -  注意：上述操作中，设置`SchedAction`、读取`SchedAction`、设置状态均在同一状态锁临界区中进行。
6. 进入`push_prev_task`。

### [`run_shadow_task`](任务切换模型-run_shadow_task（0003新版）.png)

**职责**：恢复 K 对应的用户任务。

**时序**：

1. 若调度器使用空栈则回收栈；
2. 设置 `current_stack`为 K 的栈；
3. 设置 K 的 `TaskState = Running`；
4. 设置 `CURRENT_TASK = U`；
5. 调用 `K.restore_trap_context()` 恢复 K 保存的用户 trap 上下文（地址空间已由 `kschedule` 的 K `Ready` 分支切换）；
6. 返回用户任务内部继续运行。

### [`trap_handler`（独立任务，非调度循环）](任务切换模型-trap_handler（0003新版）.png)

**职责**：handler 循环从 `TrapWaitQueue` 取 `TrapInfo`；简单 trap 直接处理；耗时、可能阻塞或目标 vspace 不同时创建子服务任务；完成后把被 trap 任务（可能为 K）置 `Ready`。

handler 由 OS 在**内核初始化时创建**，通过 `register_trap_handler(cpu_id, task) -> bool` 交给调度器；调度器校验每 CPU 唯一并把它阻塞到对应 trap 队列。数量固定为 `CPU_NUM`；之后不再创建新 handler，也不在 TrapInfo 处理中阻塞（Q-061/Q-070）。

**时序**：

1. OS 初始化时为每个 CPU 创建并登记一个 handler，handler 进入“等待 trap 队列”的循环；
2. 从 `TrapWaitQueue` 取得一条 TrapInfo 和原任务：
   1. 未取到：阻塞等待队列；唤醒后返回第 2 步；
   2. 取到：继续；
3. 调用 `TrapInfo::handle(task, is_shadow)`；由实现内部判断简单/耗时/阻塞/跨 vspace，并按返回值处理：
   1. 返回 `0`：未委派，处理成功；进入第 4 步，由 handler 唤醒原任务；
   2. 返回 `1`：已委派给子服务任务；handler 不唤醒，返回第 2 步；
   3. 返回 `-1`：处理失败；handler 暂时 panic。
4. 返回 `0` 时唤醒原任务：K 置 `Ready`；普通内核任务放回就绪队列；`task` 为 `None` 时无唤醒动作；
5. 返回第 2 步。

`TrapInfo::handle` 内部在耗时/阻塞/目标 vspace 不同时创建子服务任务：跨 vspace 时创建属于目标 vspace 的子服务任务；handler 不切换 vspace。返回 `1` 表示子服务任务负责唤醒，handler 不再唤醒。

**子服务任务**（与 handler 不是同一类型）：

- 由 `TrapInfo::handle` 在耗时、阻塞、跨 vspace 三种情况下创建；
- 只处理一条 TrapInfo，不直接访问 `TrapWaitQueue`；
- 可阻塞/中断，不受 handler 的“不阻塞/不切 vspace”限制；从创建起属于目标 vspace，不在任务内切换 vspace；可以在一个 vspace 中创建属于另一个 vspace 的子服务任务；
- 完成后由子服务任务调用 `complete_trap(task, is_shadow)` 发布原任务（K 置 `Ready`；普通内核任务入队），再释放自己；handler 不重复唤醒。

handler 数量固定为 `CPU_NUM`；之后新建的只有子服务任务，不新建 handler（Q-061/Q-070）。

有关trap处理的更多内容见[trap.md](../trap.md)。

### [`thread_entry`](任务切换模型-thread_entry（0003新版）.png)

**职责**：线程主动让权/退出入口；按 `SchedAction` 设置 `TaskState`，交给 `push_prev_task`。

**时序**：

1. 若核心数>1 或 `context_type() != Coroutine`：切换到空栈；
2. `SchedAction`设为`JustBlock`，根据原 `SchedAction`判断（JustBlock/Exit/Yield/Block）：
   1. `Action == Exit`：状态设为`Exited`；
   2. `Action == Yield`：状态设为`Ready`
   3. `Action == Block`：状态设为`Blocked`，且在调用`push_prev_task`时传入阻塞队列id；
   4. `Action == JustBlock`：状态设为 `Blocked`，不放入阻塞队列，等待外部 Waker 唤醒（`park_current`）。
   - 注意：上述操作中，设置`SchedAction`、读取`SchedAction`、设置状态均在同一状态锁临界区中进行。
3. 进入 `push_prev_task`。

## 调度路径

|地址空间|切换方向|上下文类型|场景|路径|
|---|---|---|---|---|
|同地址空间|用户态→用户态|协程→协程|正常协程切换|`run_task`（运行协程分支）→`push_prev_task`→`uschedule`→`run_task`（运行协程分支）|
|||线程→协程|用户代码主动让权|`thread_entry`→`push_prev_task`→`uschedule`→`run_task`（运行协程分支）|
|||中断→协程|用户态中断（需要硬件支持）|当前调度循环暂未支持|
|||协程→线程|用户调度器选择可恢复的用户线程|`run_task`（运行协程分支）→`push_prev_task`→`uschedule`→`run_task`（运行线程分支）|
|||线程→线程|用户调度器选择可恢复的用户线程|`thread_entry`→`push_prev_task`→`uschedule`→`run_task`（运行线程分支）|
|||协程→中断|用户态中断，用户调度器选择用户态可恢复的中断上下文|当前调度循环暂未支持|
|||线程→中断|用户态中断，用户调度器选择用户态可恢复的中断上下文|当前调度循环暂未支持|
|||中断→线程/中断|**非法路径**：发生中断后下一个运行的一定是协程类型的trap_handler|-|
||用户态→内核态|线程/协程→线程/协程/中断|异步系统调用（协程→协程的特例）；用户任务让权后选择内核任务|`thread_entry`或`run_task`（运行协程分支）→`push_prev_task`→`uschedule`→（进入内核态）trap入口→`trap_entry`（参数为2分支）→`kschedule`→`run_task`|
|||中断→协程|同步系统调用、异常、外部中断|trap入口→`trap_entry`（参数为0/1分支）→`push_prev_task`→`kschedule`→`run_task`|
|||中断→线程/中断|**非法路径**：发生中断后下一个运行的一定是协程类型的trap_handler|-|
||内核态→内核态|线程/协程→线程/协程|正常内核任务切换|同“用户态→用户态”的“线程/协程→线程/协程”|
|||中断→协程|内核线程被中断或发生异常|同“用户态→用户态”的“中断→协程”|
|||线程/协程→中断|正常内核任务切换|`thread_entry`或`run_task`（运行协程分支）→`push_prev_task`→`kschedule`→`run_task`（运行线程分支）|
||内核态→用户态|线程/协程→线程/协程|正常内核任务切换|`thread_entry`或`run_task`（运行协程分支）→`push_prev_task`→`kschedule`→（进入用户态）`uschedule`→`run_task`|
|||线程/协程→中断|恢复用户态被trap任务|`thread_entry`或`run_task`（运行协程分支）→`push_prev_task`→`kschedule`→`run_shadow_task`|
|不同地址空间|用户态→内核态或内核态→用户态|协程/线程→协程/线程|跨地址空间的特权级切换或 KPTI 模式|与上述内容基本相同，区别是：<br>1. 跨地址空间特权级切换时:内核在选根据优先级选择地址空间时，额外进行地址空间切换。<br>2. KPTI 模式：在进出内核时由硬件完成地址空间切换|
||内核态→内核态|协程/线程→协程/线程|不同地址空间的内核任务切换|与上述内容基本相同，区别是：<br>在内核选择下一任务时需要进行地址空间切换|

## 上下文类型与恢复

| 上下文 | 保存位置 | 恢复函数 | 备注 |
|---|---|---|---|
| 用户线程/协程 | K 的 TCB | `run_shadow_task` | K 完成后直接恢复；Q-049 |
| 内核线程/协程 | 当前内核任务 TCB | `run_task` | 不使用影子任务 |
| trap 上下文 | K（用户）或当前内核任务（内核） | `run_shadow_task`/`run_task` | trap 入口统一保存 |
| 线程主动让权 | 任务 TCB/栈 | `thread_entry`/`run_task` | 按 Action 入队 |
| 协程主动让权 | 协程状态机 | `run_task` | `poll` 返回 `Pending` |

## 接口影响

| 旧 | 新 | 理由 |
|---|---|---|
| D-001：用户任务 TCB 保存中断上下文 | D-004：K 保存上下文 | 缩小内核直接操作用户 TCB 的范围 |
| `krun_utask` | `run_shadow_task` | 明确“恢复影子任务”的职责 |
| 用户调度器提前设置 `CURRENT_VSPACE` | 只由内核设置 | 避免内核看到错误地址空间（Q-013） |
| 任意路径在开中断下操作 per-CPU | `Irq` interface（A1） | 共享代码不能按编译目标选择 IRQ 实现 |
| 事件源通信方式 | 接收队列通信方式 | D-003 |
| 栈由调度器/线程共用（临时） | 沿用临时设计：多核 `thread_entry` 切换到空栈 | Q-016 已关闭 |
| `Context::into_user` 负责分配用户栈 | 调度模块从 per-CPU 用户栈池取栈，传入 `into_user`；内核栈池同样 per-CPU 且为内核私有数据（Q-019） | Q-035/Q-019；接口不变 |
| `Task::restore_context()` 通用恢复 | 拆分为 `restore_thread_context()` 和 `restore_trap_context()` | 线程上下文同特权级恢复；trap 上下文执行 `sret`；避免 OS 按 TCB 类型猜语义（Q-064） |
| `is_coroutine() -> bool` | 删除，改用 `Task::context_type() -> ContextType`（`Thread`/`Coroutine`/`Trap`） | `run_task`/`thread_entry` 据此选择协程分支、`restore_trap_context` 或 `restore_thread_context`；K 固定为 `Trap`；布尔接口无法表达 trap |
| `Context::into_user_context(task)` | 删除 | 功能由 `Task::restore_trap_context()` 替代 |

## 未决 Q

暂无。

## 验证

- 用户任务被 trap：上下文在 K，K `Blocked`；handler 或子服务任务完成后 K `Ready`；`run_shadow_task` 恢复 U；
- `kschedule` 在 K `Blocked` 时不返回用户态；
- `uschedule` 只选本进程任务，不选择进程/内核任务；
- 内核任务被 trap 使用当前内核任务 TCB，不使用 K；
- 内核→用户和用户→内核方向正确；
- 接收队列迁移路径在 A4 验证；
- 栈共享场景按 Q-016 的临时设计验证；
- 仓库内无自动测试；实现时用场景走查 + 外部测例。

## 现状（非规范）

当前代码仍是 D-001/事件源方案；本文件是 A2 目标。执行安排见 [0003 计划](../../plans/0003-scheduler-refactor/README.md)，决策见 [D-004](../../decisions/0004-kernel-shadow-task.md)。

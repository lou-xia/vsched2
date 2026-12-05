---
status: draft
---

# 调度循环外可开中断调用的 API 分析

> 本文针对 Q-050 中“调度循环外开中断访问 per-CPU 数据”的问题，逐项审计内核态在调度循环外可能开中断调用的 API。结论只针对当前实现和当前约定。

## 问题

调度循环内的代码通常关中断；但内核态在调度循环外调用调度模块 API 时，调用者可能处于开中断环境。若这些 API：

- 使用 `SmpVirtImpl::cpu_id()` 访问 per-CPU 槽位，可能在中断/迁移后访问错误 CPU 的数据；
- 获取就绪队列锁，可能与当前进程的就绪队列操作互相阻塞，造成死锁；
- 访问尚未初始化或已经销毁的进程槽位，可能读到不一致状态。

因此需要逐项判断：哪些 API 依赖调用者关中断，哪些在调用场景下天然安全，哪些需要修改。

## 范围

- 只分析内核态在调度循环外调用的 API。
- `extern "C"` 导入的 `raw_trap_entry` / `raw_thread_entry` 等实际是调度循环内的跳转地址，不在本文范围。
- 不展开调度循环内部的锁序和无锁化；那部分见 [locks.md](locks.md) 与 [same-core-sync.md](same-core-sync.md)。

## 结论总表

| API | 调用场景/约定 | 开中断风险 | 结论 |
|---|---|---|---|
| `kernel_init_main` | 内核主核初始化，约定关中断 | 不会在开中断下调用 | 当前约定足够 |
| `kernel_init_secondary` | 副核初始化，约定关中断 | 不会在开中断下调用 | 当前约定足够 |
| `process_init` | 进程创建前 | 进程尚未创建，进程相关内容无其它执行流访问 | 安全；跨进程只看槽位分配 |
| `user_init` | 用户调度器初始化，进程创建前 | 同上 | 安全 |
| `process_drop` | 进程销毁 | 调用时该进程已无运行/就绪/阻塞任务 | **已定：新增 OS 约定**；释放槽位为最后原子操作 |
| `push_task_into_current` | 放入当前进程/当前特权级就绪队列 | 被中断时可能阻碍当前进程就绪队列，造成死锁 | **本轮 API 内使用 IRQ guard 关中断**；无锁化后取消 |
| `push_task` | 按任务归属放入就绪队列 | 可能操作当前进程就绪队列，死锁 | **本轮 API 内使用 IRQ guard 关中断**；无锁化后取消 |
| `push_task_into_process` | 放入指定进程就绪队列 | 目标可能是当前进程；同样有死锁风险 | **本轮 API 内使用 IRQ guard 关中断**；无锁化后取消 |
| `trap_handler` | trap 处理任务，约定关中断 | 不会在开中断下调用 | 当前约定足够 |
| `current_task_ptr` | 读取当前 CPU 的当前任务 | `cpu_id()` 旧值/迁移导致读错槽位 | 当前约定关中断；Q-055 后由 `Irq` interface 内聚 |
| `set_current_task_ptr` | 写当前 CPU 的当前任务 | 同上 | 当前约定关中断；Q-055 后由 `Irq` interface 内聚 |
| `take_current_stack` | 取当前 CPU 的当前栈 | 同上，且涉及栈锁 | 当前约定关中断；Q-055 后由 `Irq` interface 内聚 |
| 调度 API | `yield_now`、`block`、`wake` 等 | 已维护开关中断 | 安全 |

## 逐项分析

### 1. 初始化 API

`kernel_init_main` / `kernel_init_secondary` 的文档已要求调用时关中断；初始化期间还没有可被中断打断的调度循环，当前约定足够。

参考：[api.rs:41](../../../src/api.rs#L41)、[api.rs:102](../../../src/api.rs#L102)。

### 2. 进程初始化 API

`process_init` / `user_init` 调用时，对应进程尚未创建：

- 与进程相关的调度器、栈、任务等内容还没有其它执行流访问；
- 跨进程共享的内容只有 `PROCESS_INFO_TABLE` 中领取进程槽位的部分；
- 该部分使用原子指令，即使被中断，也不会导致全局状态不一致。

因此这两个 API 在开中断下被中断不会引入新的同步问题。

参考：[api.rs:153](../../../src/api.rs#L153)、[api.rs:258](../../../src/api.rs#L258)。

### 3. `process_drop`

`process_drop` 新增 OS 约定：

> 调用时，该进程下已经不存在运行/就绪/阻塞任务。

在这个前提下，释放进程槽位是最后一个操作，且使用原子指令，因此被中断不会导致全局状态不一致。该约定需要写入 OS 适配接口文档。

如果该约定不成立，仍可能有其它执行流通过进程表访问正在释放的调度器或任务。

参考：[api.rs:185](../../../src/api.rs#L185)。

### 4. 就绪队列入队 API

`push_task_into_current` / `push_task` / `push_task_into_process` 会获取就绪队列锁：

- 被中断时，中断处理可能继续访问同一就绪队列；
- 如果阻碍的是当前进程的就绪队列，可能形成死锁；
- 即使目标不是当前进程，也需要明确调用者是否允许在开中断下调用。

已决定：**本轮重构在 API 内部使用 IRQ guard 关中断**，调用者不必再包一层；等未来实现无锁化后，再取消这里的关中断。

Q-055 实施后，该 guard 通过 `Irq` interface 获取，共享代码不直接依赖 `kernel_guard`；语义仍等价于 `IrqSave`。

参考：[api.rs:277](../../../src/api.rs#L277)、[api.rs:291](../../../src/api.rs#L291)、[api.rs:337](../../../src/api.rs#L337)、[ready_queue.rs:28](../../../src/schedule/ready_queue.rs#L28)。

### 5. `trap_handler`

`trap_handler` 的文档已约定关中断环境；它本身不负责打开中断，因此不在开中断风险范围内。

参考：[api.rs:377](../../../src/api.rs#L377)。

### 6. 当前任务/栈 API

> Q-055 已决定把 IRQ 开关改为 `Irq` interface。因此下文的 `IrqSave` 内聚方案在实施时应改为接口调用：用户态 no-op，内核态使用架构实现；共享代码不直接依赖 `kernel_guard`。

`current_task_ptr`、`set_current_task_ptr`、`take_current_stack` 都通过 `SmpVirtImpl::cpu_id()` 访问 per-CPU 槽位：

- 开中断时若发生迁移，恢复后可能使用旧 `cpu_id()`；
- 从而读写错误 CPU 的当前任务/栈槽位；
- 当前文档约定关中断，但这要求每个调用点都遵守。

Q-055 已决定把 `IrqSave` 换成 `Irq` interface；这些 API 可以在内部获取 IRQ guard，把“关中断”从调用者约定变成 API 自身保证。

参考：[api.rs:388](../../../src/api.rs#L388)、[api.rs:397](../../../src/api.rs#L397)、[api.rs:414](../../../src/api.rs#L414)。

同类补充：`current_vspace` 也使用 `cpu_id()` 读取 per-CPU 的 `CURRENT_VSPACE`，文档同样要求关中断；如果统一改为 `Irq` interface，应一并处理。

参考：[api.rs:364](../../../src/api.rs#L364)。

### 7. 调度 API

`yield_now`、`block`、`wake` 等调度 API 已经维护开关中断，因此不依赖调用者额外关中断；具体路径见 [api.rs:428](../../../src/api.rs#L428) 之后的调度 API 段。

## 对 Q-050 的影响

Q-050 的“循环外 API”部分可以收束为：

- **初始化/销毁类 API**：由调用场景或新增 OS 约定保证安全；
- **就绪队列入队 API**：本轮 API 内关中断，无锁化后取消；
- **当前任务/栈类 API**：由 Q-055 的 `Irq` interface 内聚；
- **调度 API**：已维护开关中断，不需要额外处理。

因此“循环外 API 是否可能开中断访问 per-CPU 数据”已经审计完；但 Q-050 在 [kernel-shadow-task.md](../../design/kernel-shadow-task.md) 中还承担 per-CPU K 槽、handler CPU 和跨 CPU 完成/唤醒，这些不由本分析覆盖。Q-050 是否整体关闭，取决于是否把这些剩余项拆到新的 Q。

## 相关文档

- [Q-050](../../questions.md)：per-CPU 迁移/调度循环外访问。
- [same-core-sync.md](same-core-sync.md)：per-CPU 多步状态更新。
- [locks.md](locks.md)：锁盘点。
- [kernel-shadow-task.md](../../design/kernel-shadow-task.md)：per-CPU K 的停放。

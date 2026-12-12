---
status: accepted
applies_to:
  - src/interface.rs
  - src/main_loop.rs
  - src/current.rs
  - src/schedule
---

# D-006：idle 任务由调度器管理

## 背景

idle 任务用于承载“CPU 没有可执行工作”时的内核等待执行流。曾考虑由 OS 创建并管理 idle 任务，调度器只把它当作普通任务；但就绪队列不是 per-CPU 的，调度器无法把某个 idle 任务绑定到固定 CPU。多核同时睡眠时，OS 还需要自行维护 idle 任务的分配和释放，并与调度器的任务选择、唤醒和 trap 路径协调。

因此需要决定：idle 任务的所有权、创建接口和选择规则归 OS 还是调度器。

## 决策

- idle 任务由**调度器管理**，不按普通任务处理。
- 每个 CPU 一个内核 idle 任务；只在内核设置，不为用户进程或用户态中断创建 idle（Q-069）。
- OS 使用调度模块提供的 idle 入口创建 idle `Task`：pid = 0；不要求独立内核栈，可使用协程上下文；idle 入口包含平台等待循环（如 `wfi`）；初始化时通过 `register_idle_task(cpu_id, task)` 登记。
- 调度器保存 per-CPU 的 idle 指针，负责选择、恢复和生命周期管理；任务保留到 CPU 下线；栈按所选上下文的规则管理。
- idle 不进入普通就绪队列或阻塞队列，不贡献最高优先级。
- 选择顺序：K_i 为 `Ready` 时先恢复 K_i；否则只有就绪队列和接收队列都取不到任务时才选择 idle。
- 用户调度器没有任务时进入内核，由内核调度器选择 idle；用户态不直接运行内核 idle 任务。
- idle 被 trap 时，上下文保存在 idle 自己的 TCB 中，不保存到 K；`trap_entry` 参数 1 且 `IN_KERNEL == true` 时，K 或 idle 不回到普通就绪队列。
- idle 的 `context_type` 为 `Trap` 时使用 `restore_trap_context()` 恢复。

## 替代方案

- **OS 管理 idle，调度器把它当普通任务**：就绪队列不是 per-CPU，无法把 idle 绑定到 CPU；多核同时睡眠还需要 OS 维护分配/释放，否决。
- **每个进程/每 CPU 创建用户 idle**：用户态中断处理复杂，每进程每 CPU 创建 idle 开销过大；Q-069 否决。
- **不使用 idle 任务，使用等待上下文**：Q-018 已否决；删除 `SCHEDULER_WAIT_CONTEXT` 后由 idle 承担等待。
- **为 idle 增加 per-CPU 就绪队列**：会改变队列模型，影响面大于直接让调度器管理 idle；本决定不采用。

## 后果

- 新增 OS 适配接口 `register_idle_task(cpu_id, task)`；OS 必须在调度开始前创建并登记每个 CPU 的 idle。
- 调度器需要维护 per-CPU idle 指针，并保证 idle 只被对应 CPU 选择。
- trap 入口和 `push_prev_task` 需要识别 idle，避免把 idle 放回普通就绪队列。
- 用户调度器取不到任务时走 `into_kernel`，由内核选择 idle；用户态不负责 idle 的创建和绑定。
- idle 的上下文、栈和生命周期由调度器和 OS 的登记约定共同保证。

## 相关 Q/设计

- Q-018：不使用 `SCHEDULER_WAIT_CONTEXT`，由 idle 承担等待。
- Q-063：idle 任务的创建、登记、选择、trap 和唤醒。
- Q-069：idle 只在内核设置，不在用户进程设置。
- Q-017：idle/休眠核心由时钟中断唤醒，不主动 IPI。
- [同步、中断与 idle](../design/concurrency-and-idle.md)：idle 的机制、时序和验证。

# 设计索引

> 当前设计目标。`decided` 表示目标已批准，不等于代码已实现，也不等于所有实现细节已关闭；各文档“未决 Q”中的 P1 项在对应 C 切片前关闭。现状见 `reference/`（待建）和 `analysis/`。

| 设计 | 状态 | 回答 |
|---|---|---|
| [overview.md](overview.md) | decided | Layer 2 架构总览：问题、系统上下文、核心模型、执行/调度层次、通信边界、模块边界和不变量 |
| [irq-interface.md](irq-interface.md) | decided | 阶段 A1：`Irq`/`usize` 状态、用户态/内核态 vtable、共享代码替换 |
| [os-boundary.md](os-boundary.md) | draft | OS、调度模块与通信的职责；handler/idle 登记、上下文恢复、共享区信任边界及适配检查 |
| [task-model/design.md](task-model/design.md) | draft | 补充材料：任务树、目标任务模型、任务/通信/调度的职责与访问边界；不阻塞 C；状态图见 [目录索引](task-model/README.md) |
| [concurrency-and-idle.md](concurrency-and-idle.md) | decided | 同步与中断边界，以及 idle 的任务身份、选择和休眠唤醒候选方案；不重复枚举调度路径 |
| [user-interrupt-context.md](user-interrupt-context.md) | superseded | 历史过渡稿；已被 D-004 / `kernel-shadow-task.md` 取代 |
| [scheduling-loop/design.md](scheduling-loop/design.md) | decided | A2 调度循环目标路径：影子任务、trap、kschedule/uschedule、run_task/run_shadow_task；最新图见 [图索引](scheduling-loop/README.md) |
| [cross-process-wake.md](cross-process-wake.md) | decided | 跨进程唤醒的问题、VVAR 接收队列方案和未决项；选型见 [D-005](../decisions/0005-receive-queue-priority-and-tcb-data.md) |
| [communication.md](communication.md) | decided | 事件源 → 接收队列的新旧通信方案、接入位置和接收队列汇聚；选型见 [D-003](../decisions/0003-receive-queue-communication.md) |
| [reentrancy.md](reentrancy.md) | decided | 调度模块可重入总览：两个解决方向、共同不变量和设计入口；Q-050 已关闭 |
| [kernel-shadow-task.md](kernel-shadow-task.md) | decided | 内核影子任务：K 的 TaskState、per-CPU 所有权、直接恢复；决策见 [D-004](../decisions/0004-kernel-shadow-task.md)（accepted） |
| [trap.md](trap.md) | decided | A4 trap 处理：per-CPU 队列、每核 handler、TrapItem、跨 vspace 规则和生命周期 |

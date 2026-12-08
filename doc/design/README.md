# 设计索引

> 当前设计目标。`decided` 表示已批准、可以开始实现，不等于代码已实现；现状见 `reference/`（待建）和 `analysis/`。

| 设计 | 状态 | 回答 |
|---|---|---|
| [overview.md](overview.md) | draft | Layer 2 架构总览：问题、系统上下文、核心模型、执行/调度层次、通信边界、模块边界和不变量 |
| [irq-interface.md](irq-interface.md) | draft | 阶段 A1：`Irq`/`usize` 状态、用户态/内核态 vtable、共享代码替换 |
| [task-model/design.md](task-model/design.md) | draft | 任务树、目标任务模型、任务/通信/调度的职责与访问边界；状态图见 [目录索引](task-model/README.md) |
| [concurrency-and-idle.md](concurrency-and-idle.md) | draft | 同步与中断边界，以及 idle 的任务身份、选择和休眠唤醒候选方案；不重复枚举调度路径 |
| [user-interrupt-context.md](user-interrupt-context.md) | superseded | 历史过渡稿；已被 D-004 / `kernel-shadow-task.md` 取代 |
| [scheduling-loop/design.md](scheduling-loop/design.md) | draft | A2 调度循环目标路径：影子任务、trap、kschedule/uschedule、run_task/run_shadow_task；最新图见 [图索引](scheduling-loop/README.md) |
| [cross-process-wake.md](cross-process-wake.md) | draft | 跨进程唤醒的问题、VVAR 接收队列方案和未决项；选型见 [D-005](../decisions/0005-receive-queue-priority-and-tcb-data.md) |
| [communication.md](communication.md) | draft | 事件源 → 接收队列的新旧通信方案、接入位置和接收队列汇聚；选型见 [D-003](../decisions/0003-receive-queue-communication.md) |
| [reentrancy.md](reentrancy.md) | draft | 调度模块可重入总览：两个解决方向、共同不变量和设计入口；Q-050 已关闭 |
| [kernel-shadow-task.md](kernel-shadow-task.md) | draft | 内核影子任务：K 的 TaskState、per-CPU 所有权、直接恢复；决策见 [D-004](../decisions/0004-kernel-shadow-task.md)（accepted） |

阅读分工：任务模型说明对象和职责，调度循环说明函数时序；同步、中断与 idle 文档只讨论共享数据保护、中断边界和空闲等待。已有详细说明通过链接引用，尚待讨论的问题不当作定论。

本轮补充以任务模型与同步、中断、idle 两篇为主，不再按原四个 `todo-*.md` 的划分独立建文档。

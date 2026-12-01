# 调度循环设计图索引（0003 新版）

> 本目录的 `.drawio` 是当前最新的目标设计图；文字设计尚未全部同步，`design/` 和 0003 计划中的旧图仍可能指向历史内容。
> 旧图 [任务切换模型（0003版）](../../plans/0003-scheduler-refactor/任务切换模型（0003版）.drawio) 只作历史对照，不再作为最终设计源。

## 使用规则

- **红色填充**：待修改的步骤。
- **默认填充**：已实现的步骤。
- **虚线边框**：图描述范围之外的步骤；具体范围见图例。
- 图只描述设计，不替代 `design/` 的文字契约；D-004、Q-049 等决定状态仍需与图同步。
- 当前只有 `.drawio` 源文件；导出 `.png` 后补到本索引和对应文档。

## 图列表

| 图 | 内容 | 状态 |
|---|---|---|
| [图例](<./任务切换模型-图例（0003新版）.drawio>) | 颜色/边框/范围约定 | 规范 |
| [全局简化图](<./任务切换模型-全局简化图（0003新版）.drawio>) | 调度循环主干：trap 入口、调度选择、切换、恢复、返回 | 最新目标设计 |
| [trap入口（硬件入口）](<./任务切换模型-trap入口（0003新版）.drawio>) | 硬件 trap 入口到 `trap_entry` 的入口分支 | 最新目标设计 |
| [trap_entry](<./任务切换模型-trap_entry（0003新版）.drawio>) | `trap_entry` 的上下文保存、影子任务、trap 入队 | 最新目标设计 |
| [trap_handler](<./任务切换模型-trap_handler（0003新版）.drawio>) | trap 处理任务：直接处理/新建任务、原任务状态、双队列 | 最新目标设计 |
| [thread_entry](<./任务切换模型-thread_entry（0003新版）.drawio>) | 线程进入调度器的路径 | 最新目标设计 |
| [push_prev_task](<./任务切换模型-push_prev_task（0003新版）.drawio>) | 上一任务按状态入就绪/阻塞队列、阻塞队列信号量 | 最新目标设计 |
| [kschedule](<./任务切换模型-kschedule（0003新版）.drawio>) | 内核调度：进程选择、内核任务选择、切换 | 最新目标设计 |
| [uschedule](<./任务切换模型-uschedule（0003新版）.drawio>) | 用户调度：接收队列迁移、任务选择、返回内核 | 最新目标设计 |
| [run_task](<./任务切换模型-run_task（0003新版）.drawio>) | 运行线程/协程、上下文恢复、退出/阻塞 | 最新目标设计 |
| [run_shadow_task](<./任务切换模型-run_shadow_task（0003新版）.drawio>) | 影子任务恢复用户上下文、`CURRENT_TASK` 切换 | 最新目标设计 |

## 映射表

| 图 | 主要对应文档 | 待同步内容 |
|---|---|---|
| 图例 | [设计·调度循环](../../design/scheduling-loop.md)、所有函数图 | 图例变更时同步所有图 |
| 全局简化图 | [设计·调度循环](../../design/scheduling-loop.md)、[0003 计划](../../plans/0003-scheduler-refactor/README.md)、后续项目宏观文档 | 路径表、入口/返回、进程/任务选择边界 |
| trap入口 | [设计·调度循环](../../design/scheduling-loop.md)、[内核影子任务](../../design/kernel-shadow-task.md)、[D-004](../../decisions/0004-kernel-shadow-task.md) | 用户/内核入口分支、上下文保存位置 |
| trap_entry | [设计·调度循环](../../design/scheduling-loop.md)、[内核影子任务](../../design/kernel-shadow-task.md)、[D-004](../../decisions/0004-kernel-shadow-task.md) | 影子任务 K、trap 入队、用户任务状态 |
| trap_handler | [设计·通信](../../design/communication.md)、[内核影子任务](../../design/kernel-shadow-task.md)、Q-042 | 同步/异步双队列、优先顺序、原任务唤醒 |
| thread_entry | [设计·调度循环](../../design/scheduling-loop.md)、[设计·可重入](../../design/reentrancy.md) | 线程进入调度器的栈/状态路径 |
| push_prev_task | [设计·调度循环](../../design/scheduling-loop.md)、[设计·通信](../../design/communication.md) | 状态→队列、阻塞队列信号量、临界区 |
| kschedule | [设计·调度循环](../../design/scheduling-loop.md)、[0003 计划](../../plans/0003-scheduler-refactor/README.md) | 进程选择、内核任务选择、`CURRENT_TASK`/`CURRENT_VSPACE` |
| uschedule | [设计·调度循环](../../design/scheduling-loop.md)、[设计·通信](../../design/communication.md)、[跨进程唤醒](../../design/cross-process-wake.md) | 接收队列优先级、Q-041 的 TCB 数据转存、任务选择 |
| run_task | [设计·调度循环](../../design/scheduling-loop.md)、[0003 计划](../../plans/0003-scheduler-refactor/README.md) | 线程/协程恢复、退出/阻塞、栈状态 |
| run_shadow_task | [内核影子任务](../../design/kernel-shadow-task.md)、[D-004](../../decisions/0004-kernel-shadow-task.md)、Q-049 | K 状态、用户任务恢复、`CURRENT_TASK` |

## 后续同步

- 新图的设计结论写入 [设计·调度循环](../../design/scheduling-loop.md) 的路径/时序和接口表；
- 与 D-004/Q-049/Q-042/Q-041 等决定状态对齐；
- 替换 `design/scheduling-loop.md` 和 0003 计划中的旧图引用；
- 导出 PNG 并在上方图列表补链接；
- 映射表状态从“最新目标设计”改为“已同步”后，才能把旧图归档。

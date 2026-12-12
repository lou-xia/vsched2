# 决策索引

> 决策不归档；`superseded` 留在 `decisions/`，更新 `status` 和 `superseded_by`。

| ID | 决策 | 状态 | 相关 |
|---|---|---|---|
| D-001 | [被中断的用户态任务仍属于用户态任务](0001-user-task-interrupt-ownership.md) | superseded | 被 D-004 取代 |
| D-002 | [跨进程唤醒采用 VVAR 接收队列](0002-cross-process-wake.md) | superseded | 被 D-005 取代 |
| D-003 | [通信队列改为接收队列接入调度器外部](0003-receive-queue-communication.md) | accepted | Q-042（已关闭）、`design/communication.md` |
| D-004 | [被中断用户任务改用内核影子任务保存上下文](0004-kernel-shadow-task.md) | accepted | Q-007、Q-049、Q-051、Q-052、Q-018、Q-048、`design/kernel-shadow-task.md` |
| D-005 | [接收队列参与优先级，消息数据经接收队列转存 TCB](0005-receive-queue-priority-and-tcb-data.md) | accepted | Q-041、Q-044、`design/cross-process-wake.md` |
| D-006 | [idle 任务由调度器管理](0006-idle-task-ownership.md) | accepted | Q-018、Q-063、Q-069、Q-017、`design/concurrency-and-idle.md` |
| D-007 | [线程外部等待采用 Waker + park_current](0007-thread-external-wake.md) | accepted | Q-077、Q-011（async-os）、`design/scheduling-loop/design.md`、`os-contract.md` |

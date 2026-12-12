# 阶段 B：新设计与现行实现的差异分析

> 本目录是 [0003 调度模块重构](../../plans/0003-scheduler-refactor/README.md) 阶段 B 的产出。它回答“目标设计与 `src/` 现状差在哪、接口怎么变、按什么依赖改、怎么验证”，不代替 design/reference，也不写 C 阶段的实施步骤。

## 基线

- tag：`stage-a-design-closed`
- commit：`5a8c4f4`
- 设计来源：`design/scheduling-loop/design.md`、`design/trap.md`、`design/kernel-shadow-task.md`、`design/irq-interface.md`、`design/communication.md`、`design/cross-process-wake.md`
- 后续更新：Q-058–Q-067、Q-069–Q-075、Q-077–Q-078 已全部关闭；Q-076 open；Q-059 的设计修改在 commit `841d97a`；A 阶段 design 已标 `decided`，合入的 `task-model/design.md` 是补充材料，不属于 C 前置。

## 文档

| 文档 | 回答什么 | 状态 |
|---|---|---|
| [b1-path-mapping.md](b1-path-mapping.md) | 每个入口/出口的现行实现、目标设计、差异和代码锚点 | concluded |
| [b2-interface-changes.md](b2-interface-changes.md) | 旧→新→理由→受影响 OS 代码的接口表；B 阶段发现的设计缺口 | concluded |
| [b3-change-inventory.md](b3-change-inventory.md) | 改动分组、依赖、并行批次、独立编译/验证边界、需评审接口 | concluded |
| [b4-validation.md](b4-validation.md) | 构建矩阵、分组场景、外部 OS 测例、不能自动验证的部分 | concluded |
| [q-064-context-restore.md](q-064-context-restore.md) | Q-064：拆分线程/trap 恢复接口的决定与分析 | concluded |
| [os-contract.md](os-contract.md) | vsched2 对 async-os 的 vtable/ABI/接口契约；与 OS 侧改动分开 | draft |

## 结论摘要

1. **主干路径**：`thread_entry` 和 `run_task` 的协程部分与目标最接近；`kschedule`/`uschedule`/`run_shadow_task`/用户 trap 入口/接收队列基本缺失。
2. **两处冲突不能靠改名解决**：内核替用户调度器选任务、事件源/trap 队列接入；同步 trap 的入队顺序已由 Q-059 解决。
3. **接口变更 5 组**：`Task`（IRQ state/删除 `Blocking`/唤醒数据）、`Context`（`into_user` 语义/`into_user_context` 保留或删除）、`TrapInfo`（`from_task(K)`/`new_handler` 删除/`register_trap_handler` 新增/`current_shadow_task()`）、`Irq`（新增）、初始化/唤醒 API。
4. **B 阶段缺口已关闭（Q-076 为后续状态锁契约审计）**：Q-058（K 的获取）、Q-059（trap 入口顺序）、Q-060（`set_wake_data`）、Q-061（handler/子服务任务）、Q-062（发送方优先级来源）、Q-063（idle 登记/管理）、Q-064（拆分线程/trap 恢复接口）、Q-065（接收队列布局）；合入的 Q-066/Q-067/Q-069/Q-070 以及后续 Q-071–Q-074（队列移出、K 登记、中间态、idle 入口）也已关闭。
5. **设计状态**：所有 `design/` 文档已按用户确认标为 `decided`；`decided` 表示目标已批准，不表示剩余 Q 已关闭。

## 建议的下一步

Q-019、Q-058–Q-067、Q-069–Q-075、Q-077–Q-078 已全部关闭；Q-076 open；C0 已评审，C1+ 尚未开始。

## 相关文档

- [OS 契约](os-contract.md)
- [async-os 适配分析](../../../../async-os/docs/analysis/os-adaptation/README.md)
- [B1：路径映射](b1-path-mapping.md)
- [B2：接口变更表](b2-interface-changes.md)
- [B3：改动清单与依赖](b3-change-inventory.md)
- [B4：验证方案](b4-validation.md)
- [计划入口](../../plans/0003-scheduler-refactor/README.md)
- [问题台账](../../questions.md)

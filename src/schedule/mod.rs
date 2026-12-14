//! 任务调度相关的数据结构与操作

// C3-01 审核：删除事件源模块；通信结果接入由 C5/C8 的接收队列负责（D-003）。
pub(crate) mod process_info;
pub(crate) mod ready_queue;
pub(crate) mod scheduler;
pub(crate) mod trap_wait_queue;

# 代码验证入口

代码测试、构建校验和文档检查的实际脚本统一放在这里。根 scripts 下两个 check-*.py 仅兼容旧命令，export-drawio.py 是生成工具，不是测试脚本。

| 文件 | 用途 |
|---|---|
| run-checks.py | C1～C6 共用入口；默认仅主机测试和 RISC-V 四核编译；--full 增加旧矩阵/审计，--vdso 增加完整生成验证 |
| c1-irq-tests.rs | C1 IRQ mock；由 src/irq.rs 的 cfg(test) 加载 |
| c2-task-tests.rs | C2 接口/状态锁/通知竞态测试；由 src/lib.rs 的 cfg(test) 加载 |
| c3-queue-tests.rs | 复用 C2 mock，检查就绪队列优先级/FIFO/容量/并发领取与 trap 队列隔离 |
| c4-stack-tests.rs | 复用库内测试入口和 vtable 机制，检查两核/两域独立锁与栈槽、预保存栈交接、池满释放与复用；不切换真实 sp |
| c5-receive-tests.rs | 接收队列 FIFO/容量/序号复用、不透明任务投递、单消费者交接、多生产者及摘要竞争；C2 mock 中另有提前/延后唤醒交接走查 |
| c5-shared-tests.rs | 共享等待/消息计数、提前通知与并发登记、满接收队列重试、在途禁止回收、共享锁忙时不等待；由 shared_queue 的 cfg(test) 加载 |
| c6-shadow-tests.rs | 复用 C2 mock，检查 K 私有登记/去重、用户身份不透明交接、trap 状态与条目、跨线程完成/一次恢复及待回收栈槽；不执行真实 trap/sret |
| check-c2-state-access.py | C2 原始状态访问与旧接口回归审计；不是 Rust 语义证明 |
| c1-vdso-check/ | 独立 vDSO 生成器，供各阶段共用；与主仓 helper 一起固定到原上游 rosy233333 的 dca791d（已合并 PR #16） |
| check-c2-vdso.py | 复核 Task 注册顺序与动态 ELF/wrapper 偏移；--c5 检查两个 unsafe 接口；--c6 检查 K API 导出/签名和内部恢复符号 |
| check-doc-links.py、check-drawio-png.py | 文档链接与 staged 图同步校验 |

运行：

```bash
python3 scripts/code-check/run-checks.py c6
```

默认复用原有测试和编译目录，不新增验证框架。主机测试覆盖状态交接、提前/重复唤醒、接口参数、C3/C5 队列、C4 栈池和 C6 K 槽；RISC-V 编译检查共享代码及导出函数能否编译。不默认运行 vDSO 链接、QEMU 或全仓文档扫描。c2/c3/c4/c5/c6 均运行当前所有库内测试，名称不表示回退到历史代码。C5 的本域 Task 交接是手工走查，不表示生产 uschedule 已接入；C6 仍保留普通 trap 的 C7 门禁。

需要扩大检查范围时再加 `--full`（静态审计、单核 RISC-V、x86 接口）或 `--vdso`（链接和生成 wrapper）；两者可组合。c5/c6 的 `--vdso` 还编译生成 API，复用源码锁定的依赖，避免已撤回版本被重新解析；默认检查仍不增加这一步。

默认输出到 /tmp/vsched2-code-check；需要已安装工具链和缓存依赖。--vdso 的 PATH 需包含 riscv64-linux-musl-ld；受沙箱限制时需获得批准后运行。测试只证明列出的库内行为，不代替 OS/QEMU、真实上下文恢复和用户/内核双映射验证。c1 子命令在当前代码上筛选 IRQ 测试，不回退到历史 C1 代码。文档检查脚本仍可单独运行。

# 代码验证入口

代码测试、构建校验和文档检查的实际脚本统一放在这里。根 scripts 下两个 check-*.py 仅兼容旧命令，export-drawio.py 是生成工具，不是测试脚本。

| 文件 | 用途 |
|---|---|
| run-checks.py | C1/C2 主机测试、RISC-V 单/四核与 x86 接口编译；--vdso 增加完整生成验证 |
| c1-irq-tests.rs | C1 IRQ mock；由 src/irq.rs 的 cfg(test) 加载 |
| c2-task-tests.rs | C2 接口/状态锁/通知竞态测试；由 src/lib.rs 的 cfg(test) 加载 |
| check-c2-state-access.py | C2 原始状态访问与旧接口回归审计；不是 Rust 语义证明 |
| c1-vdso-check/ | 固定版本的独立 vDSO 生成器，供 C1/C2 共用 |
| check-c2-vdso.py | 复核 Task 注册顺序与 ELF/wrapper 偏移 |
| check-doc-links.py、check-drawio-png.py | 文档链接与 staged 图同步校验 |

运行：

```bash
python3 scripts/code-check/run-checks.py c2
python3 scripts/code-check/run-checks.py c2 --vdso
python3 scripts/code-check/check-doc-links.py
```

默认输出到 /tmp/vsched2-code-check；需要已安装工具链和缓存依赖。--vdso 的 PATH 需包含 riscv64-linux-musl-ld；受沙箱限制时需获得批准后运行。测试只证明列出的库内行为，不代替 OS/QEMU、真实上下文恢复和用户/内核双映射验证。c1 子命令在当前代码上筛选 IRQ 测试，不回退到历史 C1 代码。

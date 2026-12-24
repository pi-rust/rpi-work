## WorkrPi v0.1.83

- Job Agent 任务使用独立临时工作目录，或使用任务中配置的绝对工作目录，不再污染当前会话项目。
- 任务执行结束后清理临时会话和项目登记，重启后自动恢复被中断的任务。
- Job 详情限制 UTF-8 输出大小，保留可读结果和截断状态。
- 修复 Rust 1.101 release CI 的 Clippy 检查。

[查看完整变更](https://github.com/pi-rust/rpi-work/compare/v0.1.79...v0.1.83)

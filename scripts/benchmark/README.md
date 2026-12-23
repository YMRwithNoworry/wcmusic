# Windows 客户端资源 benchmark

在仓库根目录运行以下命令，采样当前运行中的 Windows 客户端 30 秒：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/benchmark/desktop-resource.ps1 `
  -DurationSeconds 30 `
  -Output desktop/src-tauri/target/resource-benchmark.json
```

脚本记录 CPU 平均值和峰值、私有内存、工作集、线程数及句柄数。CPU 百分比按逻辑处理器归一化，`private_*` 与 `working_set_*` 以 MiB 记录。比较优化前后时，请使用相同的启动状态、同一页面和同一播放状态，并分别记录空闲与播放中的结果。

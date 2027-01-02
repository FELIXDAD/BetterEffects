# SDK 0.2.20 共用消息

通用入口在 bae-aex-host 的 service.rs 和 bae-aex-runner 的 general.rs。业务实现放助手。下列签名作准。

- 助手用 `use bae_aex_host::service::Op;`，调用 `crate::general::service(op: Op, path: &str, data: serde_json::Value) -> Result<(serde_json::Value, Option<crate::general::Lease>), i32>`。不额外加 Question 或 Request。Op::Read 读一份数据，Op::Command 执行已登记命令，Op::Subscribe 订阅一类变化，Op::Frame 和 Op::Sound 借缓冲区。前三项成功没有 Lease。失败原样透传非零码，未接线、非法路径和缺内存等传输失败返回 515。订阅复用 Now 的 stamp、selected、active_comp 与已有钩子，按版本号再拉，不轮询。没有真实后续动作就返回错误。
- 借用的 Lease 可按字节读写，对同一个助手进程同一时刻只保留最近一次借用。读完可以丢弃。要交回的调用 `lease.submit(data: serde_json::Value) -> Result<serde_json::Value, i32>`，会销毁本地映射再交回原路径和编号。提交别人的、过期的、重复的编号一律失败。先提交再借下一块。需要多个长期并存的副本时，助手自己复制。
- 宿主注册 `runner.set_service("scene", |call, memory| { … });`。闭包类型为 `FnMut(bae_aex_host::service::Call, Option<bae_ipc::shm::Shm>) -> Result<(serde_json::Value, Option<bae_ipc::shm::Shm>), i32> + Send + 'static`。call 的公开字段为 op、path（完整路径）、data。仅 `Op::Submit(_)` 会传入 Some(memory)。只有 Frame、Sound 借用需要返回 Some(Shm)。不带业务常驻进程可不注册。按运行实例装一次，保留其上下文，不能持锁等待主线程。
- 路径用域/对象，每段不为空、不含反斜线、冒号、. 或 .. 路径段，不能用磁盘路径。三维场景用 scene/，文件和渲染用 io/，事件和通道用 input/，通用功能用 app/。域下可自定键名，细节放 data。时间、图层和目标只能由宿主已有上下文校验，不提供任意脚本、文件或命令执行。特定帧已有的 CompList、Moment、Picked、AsyncManager 优先复用，禁止泄漏代理路径和项目私有数据。
- 宿主在后台按域串行处理。处理器 3 秒没有答复就记一次日志并回 515。回调退出前同域的新请求直接回 515，迟到的结果会丢弃，其他域仍可用。收到超时不能推断命令已撤销，不要自动重发有副作用的请求。

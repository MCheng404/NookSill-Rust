# 技术决策记录（ADR）

本文件记录不可逆的技术取舍，格式为决定 / 依据 / 代价。
编号与标题按历史原样保留。**有四组编号重复**（历史原因，不重编号以免断掉
既有交叉引用），检索时按标题区分：

| 编号 | 两条分别是什么 |
|---|---|
| ADR-049 | 设置界面「左导航 + 右卡片」 / 点击图标没反应（捕获与前台锁） |
| ADR-104 | 磨砂边缘玻璃 3D 弯曲包边 / 扩展组件与扩展设置 |
| ADR-105 | 内存 NFR 改为可执行三条 / 插件系统采用声明式清单 |
| ADR-110 | 二级导航返回后高亮进入的组 / 换后端不省内存（DX12 最省） |

已失效的条目在标题上标注【已否决】或【已作废】，正文保留不删。

---

## ADR-001 · 渲染后端选 wgpu，不选 D3D11/D2D

**决定**：`wgpu 30`，经 `egui_wgpu::wgpu` 重导出，不单独锁版本。

**依据**：
- Rust 生态已在此层收敛（Firefox WebGPU、Bevy、egui、iced、Dioxus 原生端），DX12/Vulkan/Metal 的驱动怪癖由上游吸收。
- 原生 D3D11/D2D 更轻（30–50 MB vs 60–120 MB），但 Rust 侧没有框架用它做 UI：文本 shaping、IME、控件、测试全要自己写，且没有同行排雷。
- 实测常驻 DX12 164 MB（AMD 610M）/ 87 MB（5070），原生 D3D11 34/39 MB；差额来自 wgpu-hal + D3D12 运行时，不是驱动固有问题。

**代价**：常驻内存与体积上一个量级，Dock 的"极轻"定位正式放弃。换后端的提议已由 ADR-011 否决。

---

## ADR-002 · UI 框架选 egui，且**不用 eframe**

**决定**：`egui 0.37` + 自持 Win32 消息循环 + `egui-wgpu`。

**依据**：
- Dock 是画布：状态 → 每帧重画，即时模式天然贴合；iced 的 Elm 架构要把缓动/拖拽塞进 `update`，是逆着框架用。
- eframe 会接管事件循环，而托盘、全局热键、AppBar、`WM_NCHITTEST` 都必须在 `WndProc` 里说话。
- 附带得到一个循环、一个 device，原生弹窗（菜单/组/DWM 预览）可共存。

**代价**：输入翻译自写约 300 行；IME 需桥接。

---

## ADR-003 · 设置界面独立成 crate，不依赖 wgpu

**决定**：`nooksill-settings` 只依赖 `egui` + `nooksill-core`。

**依据**：
- 这是"可测试性"的全部来源：9 页、约 40 个控件若与 wgpu 耦合就只能靠人眼看，拆开后 kittest 可在无显示器环境点完每一页。
- 边界廉价，收益随设置项增长。

**代价**：多一层 crate 边界与 `Command` 枚举（UI 不能直接调副作用）。

---

## ADR-004 · 中文字体用系统 TTC，不打包子集

**决定**：运行时读 `C:\Windows\Fonts\msyh.ttc`（`FontData.index = 0`），按 `msyh → Deng → simhei → simsun` 顺序尝试。

**依据**：
- 打包 Noto Sans SC 子集要 +1–3 MB，而系统字体本来就在；`epaint::FontData` 支持 TTC 的 face 索引。

**代价**：无字体的机器会崩——egui 0.37 缺字形是 `panic`（`MissingGlyphPolicy::Panic`）而不是豆腐块，所以必须在第一帧之前装字体，失败时明确报错。

---

## ADR-005 · 逐像素命中用 `WM_NCHITTEST`，不用轮询

**决定**：本条已作废。ADR-008 改用分层窗口后，`UpdateLayeredWindow` 的逐像素 alpha 重新生效，alpha=0 的像素由系统自动穿透，`overlay.rs` 里手写的命中代码已删除。

**依据**：
- 这是"GPU 窗口 + 不分层"分支上的正确结论：那种形态下没有 alpha 穿透，`winit::set_cursor_hittest` 只有整窗开关，而 `WM_NCHITTEST` 是系统每次点击都会问的同步钩子，没有"关掉穿透才收得到消息"的鸡生蛋问题。
- 一旦将来放弃分层窗口、改 DirectComposition 自建交换链，这条会重新适用。

**代价**：不分层时要自己维护命中（圆角、图标形状、气泡溢出区）。

---

## ADR-006 · IME 先叠原生 `EDIT`，不硬啃 `WM_IME_*`

**决定**：设置页需要键盘输入处先叠原生 `EDIT` 控件，IME 桥接后置；现已由 ADR-044 的 `WM_IME_*` 完整实现取代。

**依据**：
- 原版 C 就是这么做输入框的；IME 组合串、候选窗定位、TSF 兼容是"看起来简单、边界极多"的活。

**代价**：原生控件不是 egui 画的，需对齐主题（圆角/内边距/字体）。

---

## ADR-007 · CPU 并行用 rayon + 专用 IO 线程，不引入 tokio

**决定**：数据并行（缩放/预乘/模糊 fallback）用 rayon；窗口扫描、favicon 下载、缩略图抓取用固定线程 + 通道。

**依据**：
- 这里没有大量并发连接，只有几条长驻线程 + 一个线程池；async 运行时的调度开销与每任务栈占用都不划算，调试也更难。
- 跨线程数据用 `ArcSwap` 存只读快照（UI 线程无锁读）；GPU 上传只在 UI 线程做（纹理与 device 绑定）。

**代价**：无。

---

## ADR-008 · 透明窗口：wgpu 表面做不到，改离屏 + 分层窗口

**决定**：wgpu 渲到 `Rgba8UnormSrgb` 纹理 → copy 到 buffer → 预乘后写 DIB → `UpdateLayeredWindow`。M3 再评估 DirectComposition（`WS_EX_NOREDIRECTIONBITMAP` + DComp visual + 自建 DXGI 交换链）。

**依据**：
- 本机 `wgpu::Instance` 选 Vulkan 时 `alpha_modes` 无 `PreMultiplied`/`PostMultiplied`；强制 DX12 仍只有 `Opaque`——wgpu 的 DX12 表面不提供 alpha 模式。
- `LoadOp::Clear(TRANSPARENT)` 的结果是黑色，不是透出桌面。
- 离屏回读是对现有渲染代码的加法；改 D3D11+D2D 会推翻 ADR-001 并重写渲染。

**代价**：每帧一次回读（Dock 尺寸约 1–6 MB）；分层窗口与 DXGI 交换链不能共存，呈现路径要整体替换。

---

## ADR-009 · 设置窗口可以是不透明的普通窗口

**决定**：设置窗口用普通无边框窗口（不透明、可拖动、带阴影），不做毛玻璃背景。

**依据**：
- 透明只对 Dock 是必需品；设置界面是模态性质的临时窗口，透明没有功能收益，却会强迫它继承分层窗口的复杂度。

**代价**：无。

---

## ADR-010 · 保留 GDI+ 实现到 M2 结束

**决定**：`nooksill-gfx` / `nooksill-ui` 保留到 M2 图标迁移完成，并排截图差分后再删。该删除已由 ADR-035 执行。

**依据**：
- 图标形状、圆角、文字基线这些细节，最可靠的对照物是能跑的旧实现。

**代价**：工作区同时构建 wgpu 与 GDI+，编译时间变长。

---

## ADR-011 · 渲染后端改用 `egui_glow`（OpenGL）替代 `egui-wgpu`【已否决】

**决定**：不换，保留 `egui-wgpu` 单栈。

**依据**：
- 换 OpenGL 要自写 FBO 离屏回读（约 250 行），并为 RDP/虚拟机落到 GL 1.1 再准备一条回退路径。
- 换来的是常驻 150–270 MB 降到 55–80 MB，但当前优先级是减少维护面而不是压内存。
- 同卡实测：wgpu-DX12 空设备 87–164 MB，原生 D3D11 34–39 MB，OpenGL 52 MB；数据保留，内存重新成为硬指标时可直接翻案。

**代价**：混合显卡上 GL 上下文可能落独显（功耗高于核显渲染），钉核显要 `WGL_NV_gpu_affinity`（仅 NVIDIA）。

---

## ADR-012 · 显卡选择按名字匹配，默认自动

**决定**：`[Graphics] Adapter` 存适配器名字，空串 = 自动；运行时在 DX12 实例里按名字匹配（先精确忽略大小写，再退化到互相包含）；匹配不到回退自动，并把候选写进日志与设置界面提示。

**依据**：
- 不存索引：DXGI 与 wgpu 的枚举顺序都不保证稳定（换驱动、插拔外接卡、系统更新），迟早出现"选了 A 实际用了 B"且无法从配置看出。
- 不用系统级 `UserGpuPreferences`：它只在进程启动时读，还要写 HKCU，便携版不该留这种痕迹。
- 失配必须回退而不是报错：配置跟着 ini 走，换机器后名字必然失效，不能因为一个显示偏好起不来。

**代价**：两块同名同型号的卡无法区分（SLI/多卡工作站）；驱动改名加了后缀时仍会回退。

---

## ADR-013 · 内存调优只动 `DeviceDescriptor`，不换框架

**决定**：只改两处——`max_non_sampler_bindings` 1_000_000 → **4096**，`memory_hints` `Performance` → **`MemoryUsage`**；空设备 164 → 102 MB（−38%），实际 spike 271 → 111 MB（−59%）。

**依据**：
- 两条都是 wgpu 文档点名的吃内存项，且都是设备创建时的一次性成本，与渲染逻辑无关，改完像素核对一致。
- 同时把 `Limits::downlevel_defaults()`（`max_texture_dimension_2d` 只有 2048）改成 `..adapter.limits()`，否则 2560 宽的 Dock 在 150% DPI 下需要 3840 px 离屏纹理，超宽屏会建纹理失败。

**代价**：`MemoryUsage` 让分配器少留余量；本项目每帧分配是几个 KB 级，影响应在噪声内。

---

## ADR-014 · 重绘由 egui 的 `repaint_delay` 驱动，不用固定间隔轮询

**决定**：`repaint_delay` 作调度信号——`ZERO` 排到 `now + 16ms`（60 fps 节流），有限值排到 `now + delay`，`MAX` 则 `None` 阻塞在 `MsgWaitForMultipleObjectsEx(INFINITE)`；每轮先把消息队列抽干再渲染。

**依据**：
- 输入不走这条路：`WndProc` 直接置 `needs_frame`，下一轮立即出帧，不牺牲响应速度。
- 实测空闲 30 秒 CPU 增量 **0.000 秒**，设置窗静止时进程完全阻塞在 `INFINITE`。

**代价**：`Duration::ZERO` 被节流到 16 ms，需要 120 Hz 或无缝拖拽动画时要改 `FRAME_PACING` 按刷新率取值。判空必须用 `is_some_and`，写成 `is_none_or` 会把"没有待办"当成"立刻要画"，空闲 CPU 从 0% 涨到 1.5%。

---

## ADR-015 · 单实例用命名互斥体，第二次启动只唤起窗口

**决定**：`SingleInstance::acquire()`——`Ok(Some)` 正常启动且 guard 活到进程结束；`Ok(None)` 时 `find_window("NookSillOverlay")` + `SetForegroundWindow` 后以 0 退出；`Err` 时照常启动。

**依据**：
- 两个实例各画一份分层窗口时，外部观测表现为"空闲还占 8% CPU"，容易被误判成渲染循环的问题。
- 互斥体本身失败宁可多一份 Dock，也不要起不来。

**代价**：窗口类名成了跨进程契约（`overlay::CLASS_NAME`），改名要同步。

---

## ADR-016 · 回读位图按 u32 搬运，不逐字节赋值

**决定**：两个缓冲都按 `&[u32]` 处理，一次位运算完成 R/B 交换：`*d = (*s & 0xFF00_FF00) | ((*s & 0x0000_00FF) << 16) | ((*s & 0x00FF_0000) >> 16)`。

**依据**：
- 1320×1080 = 140 万像素，实测 `0.80 ms/帧` vs 逐字节 `1.16 ms/帧`（1.45x）。
- 真正的开销在 GPU 回读与 `UpdateLayeredWindow`（数毫秒级），再用 `std::simd` 属优化错对象且要 nightly。

**代价**：无。

---

## ADR-017 · 配置键表表驱动，跟上游同步的代价是"加一行"

**决定**：41 个"裸 int"键放进静态表 `NUMERIC_KEYS`，`Key::Numeric(i)` 指向表内行；类型化的 35 个键（主题、边缘、枚举）仍是普通变体。

**依据**：
- 那 41 个键在上游 C 版里就是裸 `int`，没有枚举语义；表驱动之后加一个上游键 = 加一行数据，而不是改 8 处 match。
- 键的**顺序**仍显式写在 `Key::ALL`，因为写回 ini 的行序必须与 C 版一致，由 `key_table_matches_c_g_tab` 守住。

**代价**：具名常量写死了表下标，表一重排就全错（由 `numeric_constants_match_table_rows` 守）；数值键的取值域由我们自己定（上游对这些 int 完全不夹紧，越界直接进绘制代码），值域取自上游设置行。

---

## ADR-018 · 命中与放大映射按 C 版语义，不按"直觉"

**决定**：照抄 C 版两处语义——命中取"从左到右第一个"（`[slotL − g/2, slotR + g/2)` 内即返回），不是最近的那个；放大权重用 `MapActualToBase()` 把实际位置映射回基准位置再算余弦。

**依据**：
- 放大后相邻图标会重叠，两个都覆盖鼠标点时"最近"与"第一个"会选**不同的图标**。
- 直接用实际位置会让"鼠标属于哪个图标"随放大程度漂移。

**代价**：`hit_index` 参数变 9 个，但每个都对应 C 版一个全局量，拆开更难对照。条目数量变化时放弃映射（对应上游 `prevN != nItems` 的保护）。

---

## ADR-019 · egui 的原生缩放走 `ViewportInfo::native_pixels_per_point`

**决定**：自持 Win32 循环处（`input.rs`、`nooksill-dock`）构造 `RawInput` 时都补 `raw.viewports.insert(ViewportId::ROOT, ViewportInfo { native_pixels_per_point: Some(ppp), .. })`。

**依据**：
- egui 0.37 不再从 `RawInput` 直接读 `pixels_per_point`；不补时按 1.0 缩放，界面只占表面的 1/ppp，表现为"整体偏左上、尺寸偏小"，150% DPI 下文字放大后发虚。
- `screen_rect` 决定画布大小、`native_pixels_per_point` 决定缩放，两者缺一不可且症状不同（一个偏、一个虚），容易只修一个。

**代价**：无。

---

## ADR-020 · 圆角 + 渐变要自己搭网格

**决定**：`rounded_gradient()` 自建 `Mesh`：从矩形中心向圆角轮廓拉三角扇，顶点色按渐变方向线性插值。

**依据**：
- `Shape::gradient_rect()` 只是一个 4 顶点四边形，没有半径参数；支持圆角的 `rect_filled()` 只接受单色，两者不可叠加。
- 线性渐变的颜色是位置的仿射函数，三角形内的重心插值对仿射函数是**精确**的，所以这不是近似。

**代价**：`Shape::Mesh` 走 tessellator 直通分支，不做 epaint 的 1px 羽化，边缘会锯齿；补偿是在轮廓外再放一圈同色全透明顶点。

---

## ADR-021 · 搬 C 的颜色一律走 `argbc()`

**决定**：新增 `fn argbc(a, r, g, b) -> Color32`，参数顺序与 C 的 `ARGBC` 一致，所有移植颜色只走它；配 `argbc_keeps_alpha_first` 钉死语义。

**依据**：
- `Color32::from_rgba_unmultiplied(r, g, b, a)` 是 alpha 在后，逐条手抄会安静地画成另一个颜色——不崩溃、不报警，只是难看。分割线、运行指示点外圈、气泡底、图标底盘曾同时画错。
- 凡是"两边参数顺序不同"的 API，都该包一层适配函数而不是逐处小心。

**代价**：无。

---

## ADR-022 · 时钟文字归 `core::clock`，日期有横竖两套写法

**决定**：新增 `core::clock`（`ClockParts` / `clock_lines(cfg, parts)` / `ClockLine::is_date`），横排 `2026年10月30日 周五`，竖排 `10月30日` + 周几单独一行；绘制端按行数均分卡片高度（对应上游 `lh = (ch0 − 8) / nl`），时间组与日期组之间画细线。

**依据**：
- 原版 `ClockLines()` 按停靠方向分两套：竖排一行只有 21 px，塞年份会挤成一团；抄了竖排那套，横排就丢了年份。
- 把两行位置写死成 12%–56% / 54%–86% 时，`ClockShow=1/2`（只显示时间或只显示日期）会错位。

**代价**：`strftime` 之类的格式化库用不上（原版就是手拼），多语言日期格式要自己加分支；当前只做中文。

---

## ADR-023 · Dock 的输入层：鼠标用物理像素、脏标记驱动重布局、点击认"同一图标"

**决定**：
- `Dock::mouse` 存**物理像素**，只在绘制时经 `Proj::k` 换算一次；`metrics.lw/lh` 也是物理像素（`CreateWindowExW` 收的就是它）。
- 加 `dirty` 标记，`WM_MOUSEMOVE` / `WM_MOUSELEAVE` / `WM_LBUTTONDOWN` / `WM_LBUTTONUP` 都调 `mark_dirty()`，循环条件是 `dirty || anim`。
- `press_at` / `release_at` 成对判定"按下与抬起在同一图标"，主循环用返回的下标启动，不用 `hot`。
- `nooksill-dock` 也接 `SingleInstance::acquire()`，第二次启动直接退出。

**依据**：
- 逻辑点与物理像素混用时，150% DPI 下命中区整体偏移 1.5 倍（"鼠标移到图标右边才放大"）。
- `anim` 收敛后不再调 `update()`，`hot` 不会重算——悬停放大在静止状态下完全不工作。
- 少了"同一图标"这条，从图标上按下、拖到别处松手也会启动。

**代价**：无。

---

## ADR-024 · 拖拽重排：状态收进一个结构体，重排只挪一格

**决定**：
- 拖拽态收进 `Option<DragState>`（`index / pt / active / press_pt`）。
- 起拖阈值 6 px（对应上游 `abs(dx) > 6`）。
- 重排一次只挪一格，由"数有多少条目的实际中心在光标左边"得出目标下标。
- `place_for` 显式排除被拖项（传参，不从已 `take()` 的状态里读）。
- 拖动后松手不算点击；重排结果用 `pending_move: Option<(from, to)>` 单向下发给主循环。

**依据**：
- 拆成多个字段会出现"`dragging` 为真但 `dragIdx` 是 −1"的半截状态，收进 `Option` 后这种状态在类型上不存在。
- 每帧最多 `remove` + `insert` 一次，位移变化连续，`slide` 动画才自然。

**代价**：拖出栏体删除、合并成组未做；`removing` 状态位不加，避免留下"能显示却不会生效"的字段。

---

## ADR-025 · 自动隐藏：必须轮询光标，且不能每轮都重绘

**决定**：
- 开启自动隐藏时把等待超时从 `INFINITE` 改成 100 ms，每轮 `GetCursorPos()` 取一次光标。
- 收起态判据是"贴住 Dock 所在屏幕边（±1~2 px）且在窗口横向范围内"，展开态是"栏体外扩一圈"。
- 宽限期 450 ms；`busy` 为真时强制显示并刷新计时。
- 用 `need_frame` 标记按需出帧：收到消息 / `update` 跑过 / 隐藏状态变化时才画。

**依据**：
- 收起后那片区域 alpha 为 0，分层窗口按 alpha 判定命中，鼠标事件直接穿透，永远等不到 `WM_MOUSEMOVE`——只看消息 Dock 就再也弹不回来。
- 收起态若按"靠近栏体"判断则永远够不着（栏体已不在屏幕上）。
- 450 ms 用于避免鼠标划过屏幕底边去点任务栏时误弹出；每轮都重绘会变成 10 fps 的无谓渲染。

**代价**：收起态空闲 10 秒 CPU 增量 **0.000 秒**，代价是每 100 ms 醒一次。`SmartHide` 在本条落地时未实现，按常显处理并在启动日志明说。

---

## ADR-026 · 桌面预留走 AppBar，且必须 RAII 注销

**决定**：`platform::appbar::AppBar` 封装 `SHAppBarMessage` 四步（`ABM_NEW` → `ABM_QUERYPOS` → 修厚度 → `ABM_SETPOS`），`Drop` 时 `ABM_REMOVE`；每次都走 `ABM_QUERYPOS`（纯查询），结果真的变了才 `SETPOS`。

**依据**：
- AppBar 登记是系统级的，登记后 `rcWork` 永久少一块；Windows 会在进程正常或异常退出后回收，所以 RAII 不是为了兜底崩溃，而是为了"退出前就归还"，避免退出瞬间别的程序按缩小后的工作区排列窗口。
- C 版用 `hash(边, 厚度, 显示器矩形)` 判断要不要重新提交，但别的 AppBar 退出、任务栏换边、分辨率变化都不在 key 里，Dock 会卡在旧位置。

**代价**：多一次调用。正常预留时 Dock 自己的窗口位置**不变**（AppBar 从 `rcWork` 内部切走一块，两者共享同一条外边），变的是别的窗口能不能用那块地方；已有别的 AppBar 占同一侧时，必须用 `ABM_QUERYPOS` 返回的 `ab.rc` 定位，用 `rcWork` 会两个 AppBar 叠在一起。

---

## ADR-027 · 智能隐藏的遮挡判定必须枚举窗口

**决定**：`platform::occlusion` 用 `EnumWindows` 枚举顶层窗口，过滤后与栏体屏幕矩形求交，任一相交即视为被遮挡。

**依据**：
- 分层窗口在命中测试里算"在上面"，`WindowFromPoint` 会返回 Dock 自己，拿不到被它盖住的窗口。
- 过滤项缺一不可：自身窗口（自己挡自己）、`!IsWindowVisible` / `IsIconic`（最小化窗口矩形仍在原位）、`WS_EX_TOOLWINDOW` / `WS_EX_NOACTIVATE`（输入法候选、悬浮工具栏会让 Dock 莫名躲起来）、有 `GW_OWNER`、标题为空、DWM cloaked（UWP 幽灵窗口）、`Progman` / `WorkerW` / `Shell_TrayWnd`（铺满全屏会让 Dock 永远被遮挡）。

**代价**：`GetWindowTextLengthW == 0` 会误杀少数无标题全屏窗口（个别游戏/播放器），取舍是"宁可 Dock 不躲，也不要莫名其妙地躲"。智能隐藏与自动隐藏共用同一条 `tick_auto_hide`，只在入口把 `covered=false` 折算成 `forced near`；`covered` 在纯自动隐藏模式下必须忽略，否则两者互相污染。

---

## ADR-028 · 运行状态：精确匹配 exe，不做文件名猜测

**决定**：分三层——`platform::app_window::running_apps()`（枚举顶层窗口 → exe 小写路径 → 窗口）、`core::running::running_key(item)`（纯逻辑）、`core::running::refresh_running()`（返回是否有变化）。匹配只认 `item.target`（`.lnk` 解析出的真实 exe）与非空且以 `.exe` 结尾的 `item.path`，其余条目不参与匹配。

**依据**：
- 退化成"按文件名猜"会把 `网易云音乐.lnk` 与 `网易云音乐.exe` 硬凑一起，而它实际指向 `cloudmusic.exe`；猜错的结果是**给没运行的程序点亮指示点**，比"该亮没亮"更糟。
- `refresh_running` 必须返回"是否有变化"：每 1.2 秒扫一次，无条件返回 true 就是无条件重绘，空闲 CPU 从 0% 直接失守。
- 扫描周期要参与等待超时计算，否则"时间过去"不是事件，`MsgWaitForMultipleObjectsEx` 永远不返回，指示点不再更新。

**代价**：Win11 的记事本/计算器/画图是 Store 应用，`notepad.exe` 只是应用执行别名，这类条目匹配不上（指示点不亮、点击走系统转发），支持它要解析 `AppExecutionAlias` 包信息。

---

## ADR-029 · `.lnk` 解析绕过 windows crate 的 wrapper，直接调 vtable【已作废，见 ADR-063】

**决定**：本条作废，见 ADR-063。手工 vtable 调用已整体删除，改用 `windows` 生成的 wrapper。

**依据**：
- 当时判定的"wrapper 只传两个参数"来自另一个接口 `IKnownFolder::GetPath`——两个接口都在 `Win32::UI::Shell` 下且同名，按名字搜文档时串台了。
- `windows 0.62.2` 的 `IShellLinkW::GetPath(&self, &mut [u16], *mut WIN32_FIND_DATAW, u32)` 与 COM ABI 一一对应。

**代价**：原条目按"不删历史"保留，但以 ADR-063 为准。

---

## ADR-030 · 四边停靠，以及"配置不生效"的排查顺序

**决定**：窗口定位抽成纯函数 `layout::window_origin(edge, work, reserved, win_w, win_h)`，尺寸抽成 `layout::physical_size(edge, lw, lh)`（竖排要转置）；`Reserve` 只在 `Mode=0`（常显）生效，与隐藏模式冲突时启动日志明说"当前已忽略"。

**依据**：
- `physical_size` 被"建窗口"与"AppBar 厚度"两处共用，写错一处竖排 Dock 就只有一条细缝；四个方向都有测试。
- 会滑走的模式下留一块空白更怪，但用户既然打开了开关就该知道它没被采纳——不静默忽略是这一系列改动的共同原则。

**代价**：无。

---

## ADR-031 · 补齐缺失的交互：焦点、捕获、强制新实例、弹跳、快捷键、全屏

**决定**：
- `WM_MOUSEACTIVATE` 返回 `MA_NOACTIVATE`。
- `WM_CAPTURECHANGED` 调 `cancel_drag()`，清状态且**不**产出点击。
- 中键与 Shift+点击走同一条 `click: Option<(usize, bool)>` 产出的 `force` 位，跳过"激活已运行窗口"；Shift 在**按下**时读。
- 弹跳曲线照抄上游 `BounceOff()`：`x = t / 1100`，`off = |sin(x·2π)| · (1 − x·0.55) · S · 0.48`。
- `force_hide`（用户手动，优先级更高、不受鼠标位置影响）与 `hide_target` 分开存；推进条件收进 `Dock::needs_hide_tick()`（含 `hide_cur > 0`）。
- 前台是"覆盖整个显示器且无 `WS_CAPTION`"的窗口时 `SW_HIDE`，检测周期 1 s。
- `WM_SETTINGCHANGE` 收到 `ImmersiveColorSet` 立即重读主题。

**依据**：
- 不拦 `WM_MOUSEACTIVATE` 会把焦点从用户正在用的窗口抢走，"点一下整个桌面闪一下"。
- 捕获被抢走时抬起事件永远不到，不清 `press` 的话下一次点击会带着上一次的"按下"，表现为"点一下启动了上一个图标"。
- `force_hide` 与 `hide_target` 都变 false 而 `hide_cur` 仍为 1 时，动画再也不会被推进，Dock 永久消失——"要不要继续动画"应由持有动画状态的一方给出。
- `WS_CAPTION` 这一条是关键：普通最大化窗口也覆盖全屏，但不该让 Dock 消失；无边框全屏才是沉浸态的信号。

**代价**：全屏检测把空闲等待从 `INFINITE` 改成 1000 ms，实测空闲 10 秒 CPU 增量仍是 **0.000 秒**。判定逻辑只有一份（`check_fullscreen()`），诊断与实际行为共用，避免"比没有诊断更糟"。

---

## ADR-032 · 右键菜单必须有自己的窗口

**决定**：菜单是独立顶层分层窗口，共用 GPU 设备；给 `FrameRenderer` 加 `resize()`，只重建离屏目标与 DIB、保留 ctx 与管线，菜单窗口懒建一次之后只 resize。模态用 `SetCapture` + `WS_EX_NOACTIVATE` + `MA_NOACTIVATE`，不激活窗口。菜单只放当前真能执行的命令。

**依据**：
- 菜单要弹出到栏体之外，而分层窗口不会因为内容画到矩形外就被裁剪——画出去的部分直接不可见。
- 每次开菜单重建 `FrameRenderer` 要重跑 `egui::Context::default()` + 解析 CJK 字体 + 编译 wgpu 管线，几十毫秒，菜单会明显卡一下；固定最大尺寸会让下方透明区穿透，"点看不见的空白"语义混乱。
- 激活会抢焦点，用户关掉菜单后原来在用的窗口已经失焦，还得再点一次才能继续输入。

**代价**：`WM_CAPTURECHANGED` 也要当作"取消"，否则菜单会挂在屏幕上等一个永远不来的取消事件。"从 Dock 移除""添加分割线"要改条目数量 → 改窗口尺寸，属于配置热更新（ADR-033），本轮不做；分割线上右键不弹菜单，因为弹一个空窗口是对用户的欺骗。

---

## ADR-033 · 配置热更新：窗口尺寸是会变的

**决定**：链路固定为「改 `raw`（真源）→ 写回 ini → `dock.replace_items()` → 下一帧 `update()` 重算几何 → 主循环比对 `physical_size_i32()` 发现变化 → `frame.resize()` → `SetWindowPos`」；`resize()` 必须**先于** `SetWindowPos`。

**依据**：
- 谁都不直接改窗口：尺寸是几何的**结果**，几何由 `update()` 算，让调用方去算就会出现两套几何来源。
- 窗口变小而离屏目标还是旧尺寸时，`UpdateLayeredWindow` 提交的是旧尺寸位图——"只有左上角一部分被画出来"或右边留下残影。
- `replace_items` 只整份替换会让所有图标退回"首字占位"再重新加载（整条 Dock 闪一下），所以要按 `path` 把旧 `IconTex` 搬到新下标。
- `raw.len() <= 1` 时拒绝删除：Dock 变成空壳后用户没有任何可点的入口恢复它。

**代价**：重复路径（同一快捷方式放两份）只保住第一份的纹理，另一份重新加载，不影响正确性。

---

## ADR-034 · 配置格式 v2：按语义分段，键名自己定

**决定**：保留 ini 语法，换成语义分段（`[meta]` / `[appearance]` / `[appearance.background]` / `[appearance.plate]` / `[appearance.reflect]` / `[layout]` / `[behavior]` / `[behavior.group]` / `[theme]` / `[widgets.clock]` / `[menu]` / `[advanced]`，`[Items]` 与 `[Graphics]` 不变）；`Mode` → `hide_mode`，`BgMode` → `fill`；41 个数值键只分区、暂改名。

**依据**：
- `nooksill-core` 是零依赖且 `unsafe_code = "forbid"` 的，引 serde + toml 会打破整条分层基础（core 要能在无 Windows SDK 的环境单测）；自己写 TOML 子集要几百行外加一堆边角。
- 真正要脱钩的是**键名兼容**，不是语法——`Ini` 是通用 key=value 分区格式，不属于上游。
- `Mode` 实际是"隐藏方式"、`BgMode` 实际是"填充方式"，和 `hide_mode` 摆在一起才看得出谁管什么。
- 数值键大多对应尚未实现的功能（`FanArc`、`GroupFrost`），给没写过实现的功能定名字，大概率等实现时又要改。

**代价**：数值键名仍留上游的；段顺序按首次出现排列，升级后的文件里 `[Items]` 会排在 `[meta]` 前面（不影响解析）。迁移是"读到就升级"（判定条件是**没有** `[meta] version` **且** `[Settings]` 非空，只看 `[Settings]` 会误判新格式），只写一次盘。

---

## ADR-035 · 删除 GDI+ 老实现（nooksill / gfx / ui）

**决定**：删除 `crates/nooksill`（83 行）、`crates/nooksill-gfx`（969 行）、`crates/nooksill-ui`（948 行），合计 2000 行（占当时 16604 行的 12%），workspace 从 7 个 crate 减到 4 个。

**依据**：
- 它们从来不是行为基准——真正的基准是上游 C 源码 `reference/minidock.c`；这三个 crate 只是 M0 之前一次不完整的移植尝试（没有应用组、扇面、磨砂），拿半成品当参照比没有参照更容易误导。
- 两份实现已经开始漂移（GDI+ 版用动画中的 `cur` 算基准宽度导致槽位每帧漂移），"哪份是对的"每次都要重新判断。
- 它让 `cargo build` 产出两个都能启动、读同一份配置的 Dock，调试先要确认"我跑的是哪个"。

**代价**：可执行文件名从 `NookSill.exe` 变成 `nooksill-dock.exe`；要沿用旧名应在 `nooksill-gpu` 里给 bin 加 alias，而不是把老 crate 捡回来。不留 `--features legacy-gdi`（两份实现共存的成本会以另一种形式回来），不建 `archive/` 分支（git 历史可取回）。

---

## ADR-036 · 设置窗口接进 Dock 进程

**决定**：设置窗口是 Dock 进程内的第二个分层窗口——非模态、要焦点、`WS_EX_APPWINDOW` 进任务栏 + `WS_EX_TOPMOST`；`SettingsWindow::new` 直接返回 `Pin<Box<Self>>` 后再 `attach()`；写盘 400 ms 防抖且写前重新 `Ini::load`；`(changed, remount)` 分开返回。

**依据**：
- 独立进程要改完走 IPC 或重启 Dock，对"拖滑块看栏体变化"不可用；上游 C 版本来也是进程内对话框。
- 别的窗口盖上来后用户既点不到它、又没有托盘图标能唤回，所以必须置顶。
- 先 `attach()` 后移动结构体会把已释放的栈帧地址写进 `GWLP_USERDATA`，下次消息就是野指针访问（“点一下设置窗口进程就崩”，无 Rust panic）。
- `write_ini` 只管 `[meta]` 之后的配置段，直接覆盖会把 `[Items]` 全部丢掉。

**代价**：Dock 进程多一个分层窗口与一份 UI 状态。停靠边/预留/隐藏模式变更要走 `remount` 回到主循环，否则 `tick_settings` 会变成十几个参数的函数。原型 `overlay.rs`（约 600 行）与 `bin/spike.rs` 一并删除。

---

## ADR-037 · 把阻塞调用挪出 UI 线程，但只在该用多核的地方用多核

**决定**：`nooksill-gpu::worker` 起四个专用线程，各一条 `mpsc`——`IconLoader`（shell/COM 取图标，串行）、`Scanner`（运行状态与遮挡合并，两者都要 `EnumWindows`）、`DiskWriter`（串行写 ini，天然保序）、`Opener`（`ShellExecuteW` 与激活已有窗口）；结果用 `PostMessage(WM_APP_WAKE)` 敲一下，`pump` 看到它只打断等待、不强制出帧。

**依据**：
- UI 线程同时负责消息泵和出帧，五条路径（取图标、运行状态 1.2 s、遮挡 100 ms、写 ini、`ShellExecuteW`）任何一次同步系统调用都直接变成掉帧。
- 四类工作性质不同（串行 / 周期 / 保序 / 一次性），塞进一个池子会让"保存配置"排在"取 20 个图标"后面；轮询每 250 ms 又会让空闲线程不再真睡。
- 多核只用在图标像素处理（每张 256×256 要过 6 万多个像素），其余四条是 IO 等待，并行只增线程不缩短墙钟——`crossbeam-channel` / `arc-swap` 两个"计划中的"依赖因此删掉。

**代价**：结果晚一帧到几帧，图标从"启动时全部就位"变成"窗口先出来、图标陆续补上"；拖拽写盘变成停手 400 ms 后写，强杀会丢最后一次顺序调整；退出时不 join 工作线程（shell 调用可能卡在慢速路径）。顺带把 `ensure_com` 从进程级 `static Once` 改 `thread_local!`——否则只有第一个线程被初始化，其余线程的 `CoCreateInstance` 以 `CO_E_NOTINITIALIZED` 失败，表现为"图标偶尔取不到"。

---

## ADR-038 · 吸收上游 v1.6.0：23 个新键与小组件条带

**决定**：配置 76 → 99 键（23 个新键追加进 `NUMERIC_KEYS`，默认值与值域照抄上游 `DefaultCfg()`）；布局从"栏体右边挂一个时钟卡片"泛化成 `core::layout::WidgetKind` + `WidgetStrip`（复刻上游 `ord[]`、`WOrder` 交换、宽度公式 `barH × 0.92 / 0.72 / 1.16 / 2.2 / 1.6` 与 `g_ce` 汇总）；`Metrics.clock_extra` 改名 `widget_extra`。

**依据**：
- `upgrade_legacy` 会删掉 `[Settings]` 整段再按 `Key::ALL` 重写，表里没有的键在删段时一起消失——症状是"用户从 1.4 升到 1.6，配置被清空一半"。
- `WidgetKind::index()` 必须与上游枚举同序：`WideMask` 是位掩码按序号取位，换序会让老配置的双倍宽设置错位。
- v1.4.0 的几何已逐项对拍通过，所以只开时钟且 `WSide=0` 时 `widget_extra` 必须恒等于 `clock_w + gap + 6`，实测重构前后 `GEOM` 输出逐字节相同。

**代价**：五个未实现的小组件（通知 / 控制中心 / 资源监视器 / 计时器 / 专注模式）即使配置为开也不占位（`is_implemented()` 只对时钟为真），否则栏体上会留四段画不出东西的空白。`[Tool]` / `[M]` 段保留但不解析。

---

## ADR-039 · 资源监视器小组件：条带的第一个新成员

**决定**：`platform::sysinfo` 只读三源——CPU `GetSystemTimes`（累计值，用带 `prev` 的 `CpuSampler` 求差）、内存 `GlobalMemoryStatusEx`、磁盘 `GetDiskFreeSpaceExW("C:\\")`（对应上游数据源）；定时采样 + 数值变了才出帧；卡片文字按栏高定字号并量真实字宽后缩；详情面板是进程内第二个分层窗口，用 `painter` 显式定位；卡片命中走 `Dock::widget_at` 独立路径。

**依据**：
- `GetSystemTimes` 单次调用算不出占用率，第一次必须返回 0（无基线）；两个查询都不便宜，而 CPU 占用率本身只有秒级意义。
- 上游用 `GdipDrawString` 传矩形，GDI+ 会自动把字缩小到装得下，egui 不会，文字直接溢出卡片；卡片宽 `barH × 1.16`，而 `barH` 会随条目数被压缩（128 条时 76 → 37），固定字号会被裁成 "PU%"。
- `with_layout(right_to_left)` 在 `horizontal` 里拿不到剩余宽度——实测三条进度条标签都在、数值一个都没画出来。
- 卡片在栏体外侧、不在条目槽位里，必须先判卡片再判条目；面板不传带 `screen_rect` 的输入会让背景被裁、右边文字落在裁剪区外。

**代价**：`row_height` 只给行高、量不出字宽，只能走 `layout_no_wrap`。`NOOKSILL_GEOM=1` 直接打印卡片的屏幕坐标，自动化脚本不必自己推窗口偏移。

---

## ADR-040 · 计时器 / 待办小组件

**决定**：`core::tool` 不调 `Instant::now()`，所有时间相关函数收 `now_ms` 参数；待办存储只剥**一层** `d|` 前缀，不循环剥；比上游多两件事——时长可调（1..99 分钟）、面板高度按 `330 + n × 25` 算；落盘与配置分开防抖（120 ms vs 400 ms），`WriteJob` 带提交时刻的时间戳。

**依据**：
- 收 `now_ms` 让"倒计时归零"这类边界能用固定数字复现，不必 sleep 等真实时间。
- 上游只在 `v[0] == '1'` 时剥前缀，`done=0` 的条目每轮"存 → 读 → 存"都多叠一层（`0|买菜 → 0|0|买菜 → …`），而每次打勾都会存盘，正常使用中稳定恶化；循环剥会误伤合法文本（用户写 `1|foo` 会被吃成 `foo`），单层已根治累积。
- 面板有按钮和列表，命中区必须自己算（`Hits` + 逐个数）；在写盘线程里重新取时间会让秒表数字跳变。

**代价**：面板 UI 不用 egui 控件，矩形全自己算；`✓` / `✕` 不在打包字体里，改用线段绘制；分层窗口不响应 `WM_NCHITTEST`，手型光标要在 `WM_SETCURSOR` 里设。

---

## ADR-041 · 日历 / 农历：纯算法 + 一个弹层

**决定**：`core::calendar` 无 Win32 调用；农历表由 `scratch/gen_calendar_tables.py` 从上游 `minidock.c` 提取（脚本对每张表断言项数 201 / 24 / 30 / 12 / 10 / 12 / 12 / 7，文件头注明"不要手改"）；节气用平气公式不换 VSOP87；弹层 dismiss 从"鼠标移出就关"改成 `SetCapture` + "点到自己外面才关"；窗口的 8 px 透明边距要压住卡片边缘 4 px。

**依据**：
- 算法与窗口分开后，"农历算得对不对"可以穷举验证：1901-01-01 到 2099-12-31 共 72 684 天逐日「公历 → 农历 → 公历」往返、逐日连续性、以及 2020–2026 春节与三个闰月的公开锚点。
- 201 个十六进制数手抄必然错位，而错了不报错，只会让某几年的农历静默错一两天。
- 上游的 `for (i = 0x8000; i > 0x8; i >>= 1)` 照抄成 `0x8000..=0x8` 是空区间，循环一次都不跑，年长度恒为 348 + 闰月，整个农历错位两年多；正确写法按位移数遍历 `0..12`。
- 平气与本世纪真实节气最多差一天，而验收基准是"与上游对得上"，不是与紫金山天文台对得上。

**代价**：弹层开着时 Dock 收不到鼠标消息（图标悬停会冻住），与菜单一致；Esc 关不掉（`WS_EX_NOACTIVATE` 永远拿不到键盘焦点，写了也是死代码）。只能看 1901–2099。

---

## ADR-042 · 控制中心：真音量与"拉系统面板"

**决定**：分三层——`core::control`（磁贴顺序、行数、开关语义，纯数据）、`platform::audio` / `platform::sysact`（真调用）、`gpu::cc_win`（只画与判命中）。音量走 `IAudioEndpointVolume`；Wi‑Fi / 蓝牙 / 热点模拟 Win+A 拉出系统快速设置；深色模式改 `HKCU\...\Themes\Personalize` 两个 DWORD 后广播 `ImmersiveColorSet`；滑块 y 按实际行数算。

**依据**：
- `VK_VOLUME_UP/DOWN` 会改"应用程序音量"分组、在系统 OSD 上闪一下，且拿不到真实数值，滑块没法反映当前音量。
- 这三格没有稳定的公开开关接口（WinRT `Radio` 要 UWP 上下文，`netsh` 太慢且改不了蓝牙），就地切换要赌未文档化接口，赌输是"点了没反应"，更糟。
- 注册表 `= 0` 才是深色（语义是反的）；上游把滑块 y 写成"2 行磁贴之后"，但节能与热点默认都开着就是 8 个、3 行，滑块直接压在第三行。

**代价**：点这三格会弹系统面板，不是就地切换。COM 必须在调用线程初始化（忽略 `RPC_E_CHANGED_MODE`），接口指针不能跨线程，所以 `Audio` 不是 `Send`/`Sync`，由编译器守住；无音频设备时 `Audio::new()` 返回 `None`，滑块画成禁用态。有线网卡检测用 `GetAdaptersAddresses` 找 `IfType == ETHERNET_CSMACD` 且 `OperStatus == IfOperStatusUp`，建窗与每次 `show_at()` 都重查，任何失败降级为 `false`。

---

## ADR-043 · 起动台：把 700 行 C 拆成"模型 + 窗口"

**决定**：三层——`core::launchpad`（应用/文件夹/格子顺序/隐藏列表 + 拖放规则 + `launchpad.dat` 读写，零 Win32，15 条单测）、`platform::launchpad`（扫两个 `Programs` 目录，深度 4，过滤卸载器/readme）、`gpu::launchpad_win`（全屏窗口，只管画与收输入）。`drop_at(src, target, on_icon)` 把"落在图标本体（合并）还是格子空白（重排）"的判断留在 UI；文件夹成员为 0 → 整格消失、为 1 → 散开、否则保持。

**依据**：
- 700 行 C 里唯一难验证的是"拖到图标上会不会正确合并"，而它恰好最容易写错，所以像素不进模型层；少了 `on_icon`，"把 A 拖到 B 的位置想换序"永远变成"合并成文件夹"。
- 散开这一步容易漏，漏了会出现"点开一个只有一个图标的文件夹"，看起来像 bug。
- 一百个应用一次性取图标会让打开卡住几秒，所以复用 `IconLoader` 的**实现**、但自起一条线程只给当前页排任务；图标未到画字母占位，不引 loading 动画。

**代价**：添加方式改成 `WM_DROPFILES` 拖入（更符合直觉，省掉三个系统对话框），点击「＋」只打印提示；右键只保留"文件夹里右键 = 移出文件夹"，重命名与"添加到 Dock"在 ADR-044 才补。搜索框自己收 `WM_CHAR`，所以窗口必须能拿焦点。呈现失败会被 `TexturesDelta` 的 drop 断言盖住，所以 `FrameRenderer::render` 把"读回 + 呈现"包进闭包，先无条件清理 delta 再传播错误。

---

## ADR-044 · 中文输入法、起动台的菜单与重命名

**决定**：接 `WM_IME_*` 四条消息（`STARTCOMPOSITION` 清组合串并把候选窗挪到光标处、`COMPOSITION` 取 `GCS_COMPSTR` / `GCS_RESULTSTR`、`ENDCOMPOSITION` 清空、`SETCONTEXT` 必须交回 `DefWindowProc` 否则系统不画候选窗）；候选列表不自绘；组合中的拼音与已上屏文字拼起来画并加下划线；起动台的右键菜单与重命名框画在**自己窗口内**，"添加到 Dock"通过 `LaunchpadCmd::AddToDock` 抛给主循环。

**依据**：
- `WM_CHAR` 只在选词上屏那一刻给一个字符，拼音过程中按键被输入法吃掉，窗口什么都收不到——用户看到的是"程序不响应"。
- 候选框用系统那一套：用户熟悉、词库一致、翻页键不用重学；自绘候选要接 `ITfTextInputProcessor`，另一个量级且换不来可感知的好处。
- 组合部分加下划线不是装饰：用户需要看到"字还在输入法里"，否则会以为没打进去而重复输入。
- 窗口只管交互、配置改动集中在 `bin/dock.rs`，所以起动台不直接改 Dock 配置。

**代价**：`ImmGetCompositionStringW` 是"先问字节数、再取内容"，返回 UTF-16 **字节数**，0 或负数都表示没有，容易当字符数用。命中区有两个列表（格子 / 图标），只 push `icon_rects` 曾导致点图标根本不会启动应用。

---

## ADR-045 · 光标为什么一直是"忙"

**决定**：新增 `gpu::cursor` 一处维护映射——`class_cursor()` 填窗口类的 `hCursor`、`apply(icon)` / `set_hand_if(bool)` 在窗口过程里设、`client_pos(hwnd)` 自己取一次鼠标位置；七个窗口类全部给 `hCursor`，五个窗口过程补 `WM_SETCURSOR`，**持有捕获的窗口在 `WM_MOUSEMOVE` 里也设一次**。

**依据**：
- Windows 对"没有类光标、又不回 `WM_SETCURSOR`"的窗口不是退回箭头，而是退回 `IDC_WAIT`；所有窗口类都是 `..Default::default()`（即 `NULL`）。
- `SetCapture` 期间系统根本不发 `WM_SETCURSOR`，而"弹出即 `SetCapture`"的东西（模态菜单、日历、控制中心、按住图标拖动）几乎每个自绘窗口都有，所以症状"哪儿都有"。
- `WM_SETCURSOR` 的 `lparam` 低字是命中测试码不是鼠标坐标；也不能用上一次 `WM_MOUSEMOVE` 存的位置（系统先发 `SETCURSOR` 再发 `MOUSEMOVE`，会慢一格）。

**代价**：无。设置窗口原先在 `WM_SETCURSOR` 里一律设箭头，文本框上永远见不到 I 型光标，现在记住上一帧 egui 想要的形状。

---

## ADR-046 · 吸收 v1.6.5 的 19 个键 + 启动宽限期

**决定**：配置 99 → 118 键；`HPad` 在 `Key::ALL` 里照上游插在第 4 位（决定 ini 行序），在 `NUMERIC_KEYS` 里**追加在末尾**（决定 `Key::Numeric(i)` 下标）；新增纯函数 `occlusion::in_launch_grace(last_launch_ms, now_ms)`，宽限期 1.5 s，两个启动入口都打时间戳。

**依据**：
- `upgrade_legacy` 删整段重写，表里没有的键会静默归零——这是 ADR-038 同一个洞的第二次复发，所以功能可以后做，配置丢了找不回来。
- 行序必须跟上游，下标只能跟自己：`NUMERIC_KEYS` 插在中间会让 64 个具名常量全部错位，而错位编译期发现不了（`Key::Numeric(4)` 依然合法，只是指向了别的键）。
- 新启动的应用常先以最大化/全屏姿态出现（浏览器、游戏启动器），没有宽限期时点一下图标 Dock 就闪没、等窗口缩回才弹回；`now < last`（时钟异常）按"在宽限期内"处理。
- `MenuFrost` 与 `SepScale` 在上游 `DefaultCfg()` 里没有赋值，`Cfg cfg` 是静态零初始化，所以默认是 0（关）——照代码不照发布说明。

**代价**：无。

---

## ADR-047 · 合并胶囊 / HPad / 托盘小组件

**决定**：横向内边距从 `pad + 2` 改为独立键 `HPad`（默认 `Sc(12)`）；合并胶囊（`WMerge`，默认开）只在绘制层做——每张卡片的底盘改走 `paint_card_bg`，合并时直接 return，胶囊本身在 `paint` 里先于所有卡片画一次；托盘小组件 `W_TRAY` 宽 `barH × 0.72`、位置永远在最外侧，点击只做 `Win+B` 再 120 ms 后 `Enter`。

**依据**：
- 1.6.0 的 `M.padX` 恒为 10，1.6.5 默认 12，栏体两侧各宽 2 px、里面图标整体右移 2 px——这是跟上游走的有意变化，"与 v1.4.0 逐像素一致"的基线到此为止，对拍基准换成 1.6.5。
- 在布局层合并（把间隔压成 0）会让位置和上游对不上，还会牵动 `widget_at` 的命中区；上游 `RenderFrame` 画的是"首尾成员的外接框"，成员之间的 `gap + 6` 本来就留在胶囊内部。
- 上游的跨进程点击要 `SendMessage` 到 Explorer 的 `ToolbarWindow32` 再 `mouse_event`，要求两个进程同位数、工具栏结构一致，坐标算错就点到别处，而收益只省一次 Enter。

**代价**：`TrayW` 默认 1，条带默认多一个成员，所有"数成员个数"的测试要么显式 `TRAY_W = 0`、要么期望值 +1。

---

## ADR-048 · 环境烟雾：把 Taskbar Smoke 的流体模拟搬进 Dock

**决定**：把 Taskbar Smoke 的三块核心搬进 `nooksill-core::smoke` 并接到 egui——可平铺域扭曲 FBM（`Noise`）、Stam 稳定流体（`Fluid::step`）、网格 → 预乘 RGBA（`Fluid::raster`）；每帧只画一条栏体；不做 `style=texture` 风格；发射区改成贴轮廓 3 格（15 px）的窄带，掩码只一份（`Fluid::edge`）供源与光栅化共用；烟画在栏体**下面**。

**依据**：
- 烟不是"贴图平移"：密度场被速度场输运、速度场由浮力与噪声湍流驱动、涡量约束让小漩涡不肯散开、光标把烟推开——这几条叠加才有"活的"观感，预渲染动画一循环就假。
- egui 没有带纹理的 stroke，硬做只能预渲染几十张圆角环。
- 原版任务栏胶囊只有 40 px 高，整块内部当发射区没问题；Dock 栏体高 100 px，照抄会让烟被浮力顶到上沿、被边界困住，只看得见沿顶边一条细线。
- 栏体就是胶囊，烟画在上面的图标会被染成紫色；画在下面只看得见溢出的那圈光晕，这恰好是想要的。

**代价**：只在底部停靠生效；条目很少时表现为"一圈不均匀的光环"而不是"一片飘动的烟"。噪声表 40 ms（一次性），模拟 0.6 ms/帧、光栅 1.3 ms/帧（156×24 网格、390×60 位图，release），限速 30 fps 约 6% 单核——限速不只省 CPU，`FrameRenderer` 每帧要同步回读整块画面，60 fps 等于把回读翻倍；不启用时零成本。

---

## ADR-049 · 设置界面改成「左导航 + 右侧卡片」，一页一个文件

**决定**：布局换成左侧导航 + 右侧多卡片；一页一个文件（`pages/general.rs` … `pages/add.rs`），共享控件收进 `pages/widgets.rs`，加一页 = 加一个文件 + `Page` 枚举加一项；视觉基准是 `docs/settings-prototype.html`，改设计先改雏形再改 Rust。手工切两块 `Rect`（`ui.new_child(max_rect)`），起点用 `available_rect_before_wrap()`。

**依据**：
- 原来 9 页全写在 `pages.rs` 一个文件里（653 行），问题不在长而在"改一页要读全部"。
- `SidePanel` 按**根 Ui** 的可用区域布局，在子 Ui 里开面板会跟标题栏抢地方；`max_rect()` 不随已用内容收缩，拿它当起点会让两列从窗口顶端算起、直接盖住标题。
- 卡片与侧栏的表面色必须硬编码：`visuals.panel_fill` 在浅色主题下和窗口底色几乎同值，卡片会"消失"；只覆盖表面色、控件与文字仍走 `visuals`，换主题时对比度不会失控。

**代价**：`card()` 要强制撑满，否则一行 label 的卡片会缩成一小块、和同列对不齐；派生开关（磨砂 = `bg_mode == Frost`、"扫描运行中应用"同时改两个键）需要 `toggle_derived`，这类"设置项与配置键不是一对一"的映射是重构里最容易错位的地方。验收靠 `FrameRenderer::render_rgba` + `examples/settings_shot.rs` 在无显示器环境出 BMP，走与真实窗口完全相同的渲染路径。

---

## ADR-049 · 点击图标没反应：捕获、前台锁与"再点一次收起"

**决定**：
- `release_at` 必须在 `ReleaseCapture()` **之前**结算；`cancel_drag` 不再清 `click`。
- `force_foreground` 用三级阶梯（直接置前 → `AttachThreadInput` 挂到前台线程 → ALT 连击），之后复核。
- `in_front` 三条取或：句柄相等 → 同进程 → **自己没被遮挡**（`WindowFromPoint(中心点)` 的根窗口是自己）。
- 补 `ShowRunning`：`core::running::temp_keys` 只追加不重排，临时条目挂 `items` 最后一段、上限 16、不给"移除/加分割线"；扫描按需（`ScanInput::want_running`）。

**依据**：
- `ReleaseCapture()` 会**同步**给自己的窗口发 `WM_CAPTURECHANGED`，那条分支把 `press` 清成 `None`，等 `release_at` 跑到时已没人记得按在哪个图标上——每一次点击都被吞，且没有弹跳、没有日志、没有任何副作用。
- Dock 是 `WS_EX_NOACTIVATE`，点它不会拿到前台权，`SetForegroundWindow` 经常什么也不做；实际切换不是同一时刻完成，立刻复核会误判失败。
- 只认 `GetForegroundWindow() == hwnd` 时，前台是桌面（`Progman`）、是提权窗口（标题被 UIPI 挡成空）、或是应用的多窗口之一（浏览器、Electron），判据必然为假，于是永远走"显示"分支，而窗口本来就在眼前。
- `EnumWindows` 的 Z 序每轮都变，照它排会让图标互相穿插；栏体会按条目数等比缩小，几十个临时条目会压成一条细线。

**代价**：并排摆放、都没被遮挡的两个窗口，点后面那个的图标会把它收起而不是提到前台——它可见，用户不缺"看到"它。

---

## ADR-050 · 面板「点外面收起」：不能用鼠标捕获，只能轮询

**决定**：主循环加 `step_panel_dismiss`——面板可见时每 `popup::POLL_MS`（24 ms）读一次 `GetAsyncKeyState` 的左右键，发现"按下"且落点不在任何面板里就收起；同时看最低位与当前状态；落在 Dock 上放行，点条目时由 `step_click` 主动 `hide_panels()`。

**依据**：
- **只有前台窗口能抓鼠标**。Dock 是 `WS_EX_NOACTIVATE`，面板是它的子窗口，同样从不在前台——捕获"设置成功、收不到消息"，真机上点桌面毫无反应。
- `WS_EX_NOACTIVATE` 的窗口也收不到 `WM_ACTIVATE` / `WM_KILLFOCUS`，所以"失焦即关"这条路本来也不成立。
- 最低位是"自上次调用以来按下过"，能抓住两次轮询之间的快速点击，但只看它会被别的线程调过同一 API 弄丢边沿。
- 轮询不改变事件流向：那一下点击照常落到该去的地方，比捕获式"点一下只关面板"更符合直觉，也不需要 `WH_MOUSE_LL`（要额外承担钩子被系统摘掉的风险）。

**代价**：面板开着时每秒醒 42 次（每次只读两个按键状态与不超过四个矩形，微秒级），面板全关时一步都不走；键盘无法收起日历/控制中心（拿不到焦点），只能再点一次卡片。

---

## ADR-051 · 小组件文字按逻辑点排，不再"固定物理像素"

**决定**：所有小组件文字都从**卡片的逻辑尺寸**推——时钟 `line_h = (c.height() − 2·PAD_Y) / 行数`，时间 `0.70 · line_h`、日期 `0.44 · line_h`；资源卡片 `0.27 · c.height()`；两者都保留"量真实字宽、装不下就缩"的兜底。

**依据**：
- 原先一处写 `14.0 * p.k`（固定 14 px 物理字号，不随 DPI 变），另一处写 `metrics.bar_h * 0.27`（`bar_h` 已是物理像素，当逻辑点用等于 DPI 乘了两遍），于是 150% 下时钟比悬停气泡还小一圈、资源卡片反而偏大。
- `c.height()` 是逻辑点，算出的字号在 100% / 150% / 200% 下是同一个物理尺寸，栏高被条目数压缩时又同比缩小。
- 汉字在同样字号下比数字"重"，同一档字号时日期会更抢眼，所以时间 0.70、日期 0.44。

**代价**：无。旧的像素级对拍基线只覆盖栏体几何，不涉及任何几何量。

---

## ADR-052 · 内置条目的图标用矢量画，起动台补键盘操作

**决定**：`nooksill:start` / `nooksill:launchpad` 的图标用矢量画（圆角矩形 + 几何，比例照上游四格窗 0.27/0.04、九宫格 0.2/0.075），不用渐变；起动台补键盘——方向键夹在本页（左右到头翻页）、Home/End 到本页首尾、PageUp/PageDown 翻页、Enter 打开，选中格画 accent 描边，打搜索词时清空选中。

**依据**：
- 这两个条目**没有文件**，图标是现画的。走 shell 取不到就落到"首字占位"，Dock 上立着一块写着「起」的方块；`nooksill:launchpad` 被当普通文件丢给 `ShellExecuteW` 必然失败，表现为"点起动台毫无反应"。
- emoji 字体里不一定有、缺字是豆腐块，彩色字形跟其余图标不是一套语言；字体字符依赖字体覆盖，放大到 100 px 就露馅；矢量与尺寸无关、无字体依赖、缩放动画里不会糊。
- 上下翻页需要额外约定"翻到下一页的第几列"，实际用起来更容易迷路。

**代价**：无。菜单 / 重命名 / 文件夹弹层开着时方向键不归网格。

---

## ADR-053 · 起动台分类 / 标签 / A–Z：照搬语义，不照搬关键词

**决定**：`launchpad.dat` 末尾追加 `G\t<组名>`（1..=8 组）与 `C\t<应用名>\t<组号>`；老文件没有这两行就读成默认三组（办公 / 系统 / 工具）；分类号从 1 开始、`0` 表示"全部"；分类与搜索词是"与"，过滤视图只列应用不列文件夹；右键「移动到标签组…」做成二级菜单；A–Z 排的是顶层格子。

**依据**：
- 标签是"用户自己摆出来的东西"，跟格子顺序同类，不设单独开关文件。
- 原版 `LpCat` 的关键词里有 `\Windows\`，但它的 `path` 是 `.lnk` 解析出的目标 exe，我们存的是开始菜单 `.lnk` 路径，每一行都含 `\Windows\`——190 个应用全被判成"系统"。改成只认 `\Windows\System32\`、`\Windows\SysWOW64\` 与 `shell:` 前缀后是 办公 9 / 系统 0 / 工具 181。照搬启发式关键词前，先确认两边喂给它的**是什么字符串**。
- 主菜单已经有 5 项，再塞 9 个组会长得没法看。

**代价**：标签改名/删除、过滤视图里的拖拽排序未做。当前组标「（当前）」而不是 `✓`——字体里没有那个勾，画出来是豆腐块。

---

## ADR-054 · 起动台的改名框复用搜索框；过滤视图里拖动怎么算落点

**决定**：重命名不再画浮层，改由**搜索框就地接管**（改名时显示 `名字|` + accent 描边，右侧框外给「回车确认 · Esc 取消」），并同时给目标描一圈；名字上限 40 字，超框宽时缩字号而不截断。过滤视图新增 `move_app_before(src_ai, dst_ai)`：把源应用在顶层的位置挪到目标应用前面。

**依据**：
- 浮层固定画在 `y=96`、水平居中，而标签栏就在 `y=92..120`，两个字直接叠在一起；复用搜索框还能保住位置固定、命中区不变（点别处仍是"提交并退出"）。
- 名字是用户正在核对的东西，少一个字就可能改错。
- 过滤结果里相邻的两个应用在完整视图里可能隔着十几格，就地合成文件夹会让用户回完整视图找不到东西（原版在过滤视图里也只重排）；已在文件夹里的应用没有自己的顶层位置，挪不动。
- `visible_in` 按应用表顺序（扫开始菜单的顺序）返回，而拖动改的是顶层次序——按 `app_slot()` 排序才对得上，否则"拖了完全没有反应"。

**代价**：`launchpad.dat` 仍只在关窗时写盘，改名/删组/拖拽后强杀会丢；要改成防抖保存得先给 `save()` 加时间戳节流。自动化点击必须等一帧——`self.hits` 是上一帧的结果。

---

## ADR-055 · 控制中心磁贴顺序：存 id 不存位置

**决定**：`[widgets] Order=5,1,7,3,2,4,6,0`，逗号分隔的磁贴 **id**（0 无线/有线、1 蓝牙、2 深色、3 定位、4 静音、5 设置、6 节能、7 热点、8 有线），数值沿用上游 `[Cc] Order`；三条回退规则——关掉的磁贴保留位置、有线/无线共用一个槽位、`Order` 里没提到的追加末尾；拖动即时换位不做拖影，阈值 6 逻辑点，换过位就不再触发点击；落盘只把新顺序交给主循环走 400 ms 防抖，没拖过不写这一行。

**依据**：
- 存位置会被"开关一个磁贴"挤乱：把设置拖到第一格、后来关掉节能，用位置存会让重开的节能插到中间；用 id 存则"顺序"与"谁显示"无关。
- 3 列 × 3 行的格子只有 107×100，拖影会把底下的格子遮住一半，反而看不清会落到哪；即时换位本身就是最好的预览。
- 空 `Order=` 会让排查配置的人以为用户调过顺序（`[Graphics] Adapter` 是反例——那里空串有"自动"的语义，必须写）。

**代价**：设置界面里没有"恢复默认顺序"按钮，用户弄乱后只能手改 ini（删掉 `Order` 即可）。

---

## ADR-056 · 分割线拖动缩放：状态机放在 Dock 里，不在窗口过程里

**决定**：状态机放 `gpu::dock::Dock`，`press_at` / `drag_to` / `release_at` / `cancel_drag` 四个入口各加一个分支，窗口过程只多"设光标形状"；`press_at` 里**先于**普通拖拽判定（命中分割线且 `SepScale != 0` → 进入缩放，`press = None`、`drag = None`）；缩放比例以**按下那一刻**的 `icon0/zoom0` 为基准，`zoom` 同比后另夹 `32..220`，`(dy * 0.6) as i32` 截断不四舍五入，捕获被抢走时清缩放态但保留已改尺寸。

**依据**：
- `wndproc` 只拿得到 `Dock` 的裸指针（`GWLP_USERDATA`），拿不到 `App`，而缩放要改 `cfg.icon_size` / `cfg.zoom_size`、标脏、通知写盘。
- 顺序反了会把这一下当成"拖动分割线重排"，而分割线本来就不该被拖走；`release_at` 里缩放态必须返回 `None`，否则每次调完尺寸都会顺带启动一个应用或弹出系统面板。
- 用每帧当前值作基准会累积取整误差，来回拖回原位回不到原尺寸。

**代价**：`dy` 是客户区物理像素、`icon_size` 是配置逻辑值，高 DPI 下拖同样距离变化更慢，且栏体贴底时长高会让窗口上沿上移、对 `dy` 有阻尼——上游同样如此，保持一致比"修正手感"更重要。防闪烁靠两处：`drag_to` 里 16 ms 节流后再比较 `icon != cfg.icon_size`，主循环 `step_relayout()` 只在 `physical_size_i32()` 真变时重建（实测一次 40 px 拖动只有 3 次重建）。

---

## ADR-057 · 毛玻璃在 CPU 上做，不接 glass-backdrop 的 SPIR-V 管线

**决定**：只用 `glass-backdrop` 的三个**数据**模块——`capture`（GDI 抓屏）、`blur`（与 WGSL 同一份高斯权重）、`glass_sdf`（圆角 SDF）；模糊在 CPU 上做，结果当普通 egui 纹理画在 UI 最底层。

**依据**：
- 本项目没有交换链（ADR-008）：渲染是 `egui → 离屏 sRGB 纹理 → CPU 回读 → 预乘 BGRA DIB → UpdateLayeredWindow`，接它的 pass 等于再开一条 Vulkan 呈现路径，收益与复杂度不成比例。
- `fs_glass` 的折射 / 色散 / 2.5D 高光边与项目的纯平基调冲突（用户明确排斥渐变、折射、内发光）。
- 权重仍取自上游，`normalized_gaussian_weights` 改一边另一边会红。

**代价**：模糊是 CPU 开销，捕获分辨率必须降到 25% 才能接受（亚克力只看卷积结果，25% 与 100% 肉眼无差）；抓屏与模糊都在自己的线程上排队，不能和渲染重叠。

---

## ADR-058 · 实时背景用独立抓取线程 + `WDA_EXCLUDEFROMCAPTURE`

**决定**：面板显示前 `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`，隐藏时恢复 `WDA_NONE`；可见期间起 `nooksill-frost` 线程做「抓屏 → 与上一帧逐字节比较 → 变了才模糊 → `ColorImage` 经通道回传 → `WM_APP_WAKE` 叫醒 UI 线程」；节拍 100 ms，连续无变化时间隔翻倍退避到 800 ms，一有变化立刻复位。

**依据**：
- 面板已上屏时 GDI 抓到的是"桌面 + 面板自己"，直接当背景会得到无限嵌套的镜像。
- 实测（分层窗口铺纯红 + 底下绿窗口）：不排除时抓到 R255 G0 B0，排除后抓到 R0 G200 B0，恢复后回到前者——排除后读到的是**背后**的真实内容，不是黑色也不是自己。
- 必须在 `ShowWindow` **之前**设：之后才设，中间那一帧会抓到"桌面 + 自己"，实时层里闪一下镜像。
- 不做"抓之前临时排除、抓完恢复"：`SetWindowDisplayAffinity` 到 DWM 生效是异步的，要靠 `DwmFlush` 等一次合成（+33 ms/次），且那段时间用户截屏会缺一块。

**代价**：面板可见且开着毛玻璃时，它在**所有**屏幕捕获里消失——截屏、录屏、共享屏幕、任务栏缩略图都看不到它；关掉 `LpFrost` / `UiFrost` / `MenuFrost` 即恢复。抓屏线程自己做模糊（640×400/r=12 约 20 ms），并扣除本轮实际耗时，节拍才是稳定 100 ms 而不是"100 ms + 耗时"。

---

## ADR-059 · `blur_rgba` 改成平面布局 + 转置写

**决定**：拆成三个 `f32` 平面 → 横向卷积（结果**直接按转置写**）→ 再横向 → 交错回 RGBA。第二次卷积把"列"当行读，两趟内层都是连续切片点积。

**依据**：
- 原实现是交错 RGBA，内层按步长 4 取同一通道、每个 tap 一次 `clamp`，每次乘加约 3.7 个周期；实时路径每秒十次，40 ms/次不可接受。
- 640×400/r=12 从 40 ms 降到 20 ms，384×240 从 14 ms 降到 7 ms；`separable_blur_matches_naive_2d` 用朴素二维卷积逐像素对拍，误差 ≤1。

**代价**：多两块 `f32` 平面缓冲（640×400 各 1 MB），不值得为省这点内存改回交错。圆角遮罩只遍历四个角方块（半径以外覆盖率恒 255），`corner_only_alpha_matches_full_scan` 保证与整幅扫描逐字节相同。

---

## ADR-060 · 显示/命中判定收敛到一条"停靠带"热区

**决定**：`Dock::hot_phys()` 给出**一条**矩形——图标条 ∪ 小组件条带，外加两者之间 6 px 视觉缝与朝停靠边的投影留白（窗口物理坐标）；`layout::near_dock()` 是纯函数，两态共用同一套几何，差别只有容差（展开时多 32 px 回滞，施密特触发器）；判定输入（光标、热区、工作区、伸展量）全部显式传参，Win32 只剩 `GetCursorPos` / `GetWindowRect`。

**依据**：
- 原先展开态只认图标条 `bar_l..bar_l+bar_w`，光标停在时钟/控制中心/资源卡片上时判"不靠近"，450 ms 后收起；收起后光标仍贴屏幕底边且在窗口宽度内，立刻判"靠近"弹出——日志实测每 450 ms 翻转一次。
- 输入显式化后"光标在时钟上算不算靠近"可以写成断言，而不是靠人挪鼠标看它抖不抖。

**代价**：热区比"能看见的栏体"略大（含投影留白与 32 px 回滞），光标在 Dock 外一指宽处仍会让它保持展开——宁可多留一会儿，也别在用户手底下抽搐。同时修掉两处同源问题：遮挡判定也算小组件条带；`busy` 加上"面板/设置/起动台开着"。

---

## ADR-061 · 收起之后不再出帧：唤醒 ≠ 要出帧

**决定**：`Pumped` 增加 `Wake`——一批消息里只要出现过非 `WM_APP_WAKE` 的消息才算 `Frames`，否则只打断等待、不置 `need_frame`；出帧条件加 `!dock.fully_hidden()`（`hide_cur > 0.999` 时一帧都不画）；`step_smoke` 与 `wait()` 里的烟雾节拍同样按 `fully_hidden()` 停摆。

**依据**：
- `PostMessage(WM_APP_WAKE)` 是后台线程的统一唤醒手段，智能隐藏的扫描线程按 100 ms 回传一次，每次 `wake()`——收起状态每秒 10 条唤醒就是每秒 10 帧白画。
- `step_smoke` 在收起时直接 `return false` 而**没有推进 `next_smoke`**，`wait()` 用 `next_smoke` 算还要睡多久，于是 `left` 恒为 0、`timeout = 1 ms`，主循环以约 1000 Hz 空转——日志里完全看不出来，只有 CPU 占用降不下去。
- `!fully_hidden()` 是兜底：即使将来又有哪条路径置了脏标记，也不会画一张屏幕外的图。

**代价**：收起状态仍按 100 ms 醒一次（要轮询光标才能"探头"弹出），但每次只做几次只读判定，实测收起 8 秒 0 帧、CPU 0.26% 单核。`Wake` 不等于"什么都不用处理"：仍要 `DispatchMessage`，面板类窗口的 `WM_APP_WAKE` 就是在自己的窗口过程里把 `next_repaint` 置为现在。

---

## ADR-062 · 烟雾网格的身份只认尺寸，位置每帧更新

**决定**：`Fluid::ensure(w, h, seed, bar, thickness)`——`bar` 是格坐标矩形，**不参与身份判定**，只有 `(w, h, seed)` 变了才重建；掩码 `build_edge` 每次调用重算（O(格数) 距离场，约 0.1 ms）；网格取整窗尺寸并按 `GRID_BUCKET` 分档。

**依据**：
- 原实现把"栏体在网格里的位置"编码成四边 margin，网格尺寸跟着栏体走——悬停放大时栏体每帧变长 → 每帧重建 → 速度场与染料清零 → 烟闪烁（实测 grid 从 300x49 跳到 341x49）。
- 悬停时窗口本身也会变宽（1496 → 1720 px），不分档仍会跨档重建。
- 竖停靠与横停靠的长宽比差十倍，固定尺寸要么浪费内存要么不够用，分档是"够稳定"与"不浪费"之间的折中。

**代价**：整窗网格比原来的"栏体 + margin"大 3～12 倍，但 `raster` 对未点亮的格子提前返回，实测帧率不变（21–26 fps）。

---

## ADR-063 · 第二轮依赖库官方 API 审查：ADR-029 作废，改用生成 wrapper

**决定**：
- 删掉 `Interface::vtable` / `as_raw` / `PWSTR` 的手工 COM 调用，直接用 `windows` 生成的 wrapper。
- `platform::icon::draw_into_dib` 改走内存 DC：`SelectObject(dib)` → `DrawIconEx` → `GdiFlush` → 恢复旧对象 → `DeleteDC` → 读 `bits` → `DeleteObject`；所有可能提前 `?` 的计算挪到创建 DIB 之前。
- 回读：`poll` 返回后用 `try_recv()` 取代 `recv()`；`get_mapped_range()` 取像素包进闭包，所有路径都走到 `unmap()`；行去对齐抽成纯函数 `unpad_rows`。

**依据**：
- 依据一律取本地 cargo 缓存里的依赖源码 + Microsoft Learn，不凭印象改。逐字核对 `windows-0.62.2`：wrapper 与 COM ABI 一一对应，ADR-029 抄下的"错误签名"其实是 `IKnownFolder::GetPath`。
- 原 DIB 兜底把屏幕 DC 交给 `DrawIconEx`、从未把 DIB 选进 DC，后果是**图标画到屏幕左上角、DIB 恒全 0**，第三层兜底永远返回 `None`——前两层覆盖了绝大多数现代图标，所以这个"看着实现好了、其实一次都没跑通"的分支一直没被发现。
- `poll` 返回后回调必然已调用（`PollType::Wait` 文档），驱动异常时 `try_recv` 能给出可报告的错误而不是让 UI 线程永久挂死；`unmap` 漏掉会让**此后每一帧**的 `map_async` 都失败。

**代价**：无。核对后**不改**的六项一并记下以免重复试：`textures_delta` 顺序（官方也是先 `set` 上传、submit 后才 `free`）、`Context::run_ui`、`update_buffers` → `render` 顺序、`RendererOptions::dithering`、rayon 的 `into_par_iter().filter_map().collect()`、`PollType::wait_indefinitely()`。

---

## ADR-064 · MSRV 跟随依赖，lint 豁免改用 `#[expect]`

**决定**：`rust-version` 1.88 → 1.95；不再用 `#[allow]` 兜底——必须保留的豁免改 `#[expect(..., reason = "...")]`，不再触发的直接删，死代码删掉而不是留占位函数；新增/修改的代码注释用纯英文、简短。

**依据**：
- egui 0.37 / egui-wgpu 0.37 的 `rust-version = 1.95`，原声明低于依赖下限，在 1.88–1.94 上根本编不过。
- `#[expect]` 在 lint 不再触发时报 `unfulfilled_lint_expectations`（`-D warnings` 下是编译错误），本轮靠它抓到一处挂错函数的 `#[allow(clippy::too_many_arguments)]`：它挂在 3 参数的 `frost_spec` 上，9 参数的 `show_menu` 另有一份。

**代价**：升级 rustc / clippy 时阈值变化会让部分 `#[expect]` 变错误，需要当场判断是删豁免还是改代码——这正是要的反馈。直接依赖已是 crates.io 最新，本轮只更新传递依赖；`glass-backdrop` 的上游 HEAD 等于固定 rev，无更新空间。

---

## ADR-065 · frost 用 GPU compute，呈现路径零中间缓冲

**决定**：`blur_gpu.rs` 用 WGSL 两趟可分离高斯 + 圆角 coverage，输出 `Rgba8Unorm` storage texture，经 `Renderer::register_native_texture` 注册给 egui；权重与边界夹取沿用 `glass_backdrop`，CPU `blur_rgba` / `compose` 保留为回退与测试基准，GPU 不可用时自动退回；`Live` 线程只抓屏、字节用 `Arc` 共享、不碰 device；`Offscreen::with_mapped_pixels` + `present::upload_rgba_strided` 在映射期间直接写 DIB。

**依据**：
- CPU blur 在 640×400 / r=12 实测（debug）242 ms/次，而实时路径每 100 ms 一次，是最大的单点 CPU 开销。
- egui-wgpu 0.37 的纹理格式正是 `Rgba8Unorm`，与 CPU `ColorImage` 路径颜色空间一致，所以可以零回读且逐像素对齐。
- 实测（debug）GPU 提交 1.78 ms/帧、10 帧排空 30.66 ms，呈现 6.78 → 6.01 ms/帧（1.13x），像素一致；两条真机 `#[ignore]` 测试逐通道差 ≤1。

**代价**：每个开毛玻璃的窗口多一份 compute pipeline 与 GPU 缓冲（首次调用懒创建）；WGSL 与 CPU 公式必须同步改，否则一致性测试立刻红。

---

## ADR-066 · 所有像素着色器统一到 GPU compute 框架

**决定**：`gpu/shaders/ShaderRuntime` 统一 device/queue、pipeline 缓存、`Rgba8Unorm` 输出纹理、egui native texture 注册与回读，WGSL 分文件；frost 迁入框架，烟雾 raster + post 合成一趟 compute 并直接注册，图标圆角遮罩与烟团贴图同样走框架；CPU 实现全部保留为回退与像素级基准；工作线程允许提交 wgpu compute，不变式收敛为「不碰 `egui::Context`，纹理注册必须在 UI 线程」。

**依据**：
- CPU 侧仍有四类逐像素着色器，WGSL 与 CPU 公式分散，无法统一验证。
- 烟雾 raster/post 每帧约 1.2 MB 位图上传（30 fps ≈ 36 MB/s），合成一趟 compute 可消除。
- `Device` / `Queue` 是 `Send + Sync`，工作线程提交 compute 不需要额外机制。

**代价**：烟雾每帧仍需上传 `al|ox|oy` 三个流场（约 0.6 MB，比原 1.2 MB 少一半）——彻底消除要连 `Fluid::step` 一起 GPU 化，但流体是混沌系统，逐像素一致性不可验证。图标与烟团 GPU 化后仍需一次低频回读（≤256 KB）。`present::swap_rb` 是 GPU→CPU、Win32 DIB 是硬约束，`platform::icon::bgra_to_rgba` 是 GDI 格式重排且 platform 不依赖 wgpu，两者都不迁。质量验证是 7 条 `#[ignore]` 真机测试逐通道差 ≤1。

---

## ADR-067 · 帧率可配、取消硬上限、缩减常驻内存

**决定**：`[performance]` 新增 `FrameCap`（0 = 不限，默认）、`VSync`（按 `DwmGetCompositionTimingInfo` 实际刷新率对齐）、`Msaa`（0 自动 / 1/2/4 强制，下次启动生效），`CONFIG_VERSION` 2 → 3；删除 `SMOKE_FRAME` / `next_smoke`，活跃态统一由 `perf::pacing_ms` 决定唤醒间隔；设置窗口 `repaint_in()` 并入 `wait()` 的 timeout，面板轮询 24 → 8 ms；CJK 字体改 `OnceLock<Arc<FontData>>` 全进程共享，MSAA 按面积自适应（> 2 M 物理像素用 2x）。

**依据**：
- 原先主循环有三处硬编码帧率上限（烟雾 33 ms、动画 16 ms、设置窗口 16 ms），用户无法调整。
- 每个 `FrameRenderer` 各自把 8.04 MiB 的 `msyh.ttc` 读进内存；2560×1600 窗口单块 4x MSAA 纹理 62.5 MiB。
- 字体共享与面积自适应 MSAA 不改变像素输出；真机 DWM 刷新间隔实测 16 ms，动画最大唤醒延迟 16 → 1 ms，设置窗口最长停顿 1000 → 1 ms。

**代价**：默认不限帧率时，烟雾/动画开启会持续同步回读，CPU 占用上升，用户可用 `FrameCap` 或 `VSync` 收回；大窗口 2x 的抗锯齿略弱于 4x，`Msaa=4` 可强制恢复，且只在启动时读。空闲态仍睡满 `FS_CHECK_MS`，"空闲 0 帧"不变。

---

## ADR-068 · 呈现成本实测：暂不上 DirectComposition

**决定**：**不**引入 DirectComposition / swapchain，`UpdateLayeredWindow` 保持不变；新增 `crates/nooksill-gpu/examples/present_bench.rs` 长期作为呈现路径的测量工具（真实分层窗口，alpha 1/255 不可见但走完整合成路径）；`present_dirty`（`UpdateLayeredWindowIndirect` + `prcDirty`）已实现但**不接入运行时**。

**依据**：
- release 实测（1000 次/档，取 p50）：1320×1080 upload 0.79 ms + present 0.22–0.49 ms，2560×1440 分别 2.04 / 1.36 ms；整条呈现路径占 60 Hz 预算 6%（1320×1080）到 21%（2560×1440）。
- ADR-008 的 2 ms 门槛只在 2560×1440 被轻微触碰，而 DComp 要付的是呈现层重写 + ADR-008 作废。
- debug 的 6.01 ms 几乎全是 CPU 侧换序（`swap_rb`），release 只剩 0.79 ms；`swap_rb_strided` 加 AVX2（一条 `vpshufb` 换 8 个像素，行尾重叠整向量写）后降到 0.09 ms（8.7x），2560×1440 从 2.04 降到 0.44–0.60 ms。
- `prcDirty` 在 MSDN 上只是 hint，且 egui 不暴露 damage 区域，传全窗口矩形等于没优化。

**代价**：bench 只量 API 调用与位图拷贝，不含 DWM 合成线程的 GPU 工作，所以证明不了"不会掉帧"。另记一条测量前提：同一份源码 `cargo clean` 前后重新编译会有 0.7% 的字节差异（浮点收缩/FMA 影响字形 AA），"逐像素一致"只能在同一构建内比。

---

## ADR-069 · 节能磁贴读真实方案，用 API 而不是 spawn `powercfg`

**决定**：`sysact::active_power_scheme()` 用 `PowerGetActiveScheme` 读真实方案（构造时与每次打开面板时各读一次）；`PowerSaver` 进入节能前记住当时方案、退出时还原，无记忆才退回「平衡」；切换改用 `PowerSetActiveScheme`；有线网络磁贴指向 `ncpa.cpl`。

**依据**：
- `CcEnergy` 是"要不要显示这一格"，不是"现在是不是节能模式"，按它显示会在点一下之后才和系统对上。
- `powercfg.exe` 每次点都要起一个进程，慢且可能闪窗口；退出节能时一律切回「平衡」会改掉用户本来在用的「高性能」。
- `PowerGetActiveScheme` 返回 `LocalAlloc` 出来的 GUID 指针，拷一份再 `LocalFree`，耗时微秒级，与 shell 调用差三个数量级；`toggle()` 返回回读值，"界面显示与系统实际不一致"从结构上消失。
- 有线用户要的是网卡列表（禁用/启用/诊断），不是 Wi‑Fi 状态页。

**代价**：精简系统/策略禁用 `powrprof` 时读不到方案，退化为"关"（点击仍会尝试设置，失败则状态不变、不假装成功）；"进节能前的方案"只存在进程内，重启后退回「平衡」，避免把陈旧状态写回用户系统。附注：面积自适应 MSAA 选 2x 时必须请求 `TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES`，否则 `create_texture` 按 WebGPU 规范只认 [1,4] 而 panic——`perf::resolve_samples` 以设备实际可接受为唯一判据，不可用时**向上取 4**，不悄悄砍抗锯齿。

---

## ADR-070 · 版本号单一来源：构建期算一次，三处分发

**决定**：唯一的版本计算逻辑放 `scripts/version.rs`，被 `crates/nooksill-core/build.rs` 与 `crates/nooksill-gpu/build.rs` `include!`；规则是 `NOOKSILL_VERSION` 有值→原样用、`PROFILE=release`→`X.Y.Z`、否则 `X.Y.Z-dev.<构建编号>`（构建编号取 `NOOKSILL_BUILD` → `git rev-list --count HEAD` → 0）；分发三处——`cargo:rustc-env`（关于页）、VERSIONINFO（属性页）、`target/<triple>/<profile>/NOOKSILL_VERSION`（`scripts/package.sh` 拼产物名）；`Cargo.toml` 版本改为与 CHANGELOG 同号（0.9.25），删掉 `APP_VERSION`。

**依据**：
- 产物名、关于页、属性页三者不一致是最容易在发版时翻车的地方，而"再算一遍"是这类不一致的根源；让 build script 算一次、把结果落成文件、下游只读不推，就把问题从流程问题变成结构问题。
- 构建编号用 git 提交数而不是时间戳：同一棵树在任意机器上得到同一个号，`cargo clean` 前后不跳变，出包可复现；CI 用 `run_number` 是因为没有完整 reflog。

**代价**：debug 号随提交单调增长，与 CHANGELOG 的小版本号是不同维度；`rerun-if-changed` 挂在 `.git/logs/HEAD` 上，提交后第一次构建会重编 core 与 gpu；`include!` 共享源码不能写 `//!` 文档（E0753），所以 `scripts/version.rs` 用行注释。

---

## ADR-071 · 应用内更新：WinHTTP + 镜像测速 + DoH 只做判据

**决定**：HTTP 用 WinHTTP 不引 `reqwest`；JSON 自己解析（300 行 `json` 模块）；镜像列表写死、顺序每次由真实请求（DNS + TLS + 首字节）测速决定，够快就立刻用（默认 600 ms），直连排最后；DoH 只做判据——与系统解析结果完全不相交才判污染并禁用直连；替换自己靠一段 `cmd`（轮询 `tasklist` 等本进程退出后 `move /Y` 再 `start`，下载先落同卷的 `NookSill.update.exe`，校验不过不落盘）；两个开关藏在连点版本号 5 次解锁的高级卡片里。

**依据**：
- 三个请求（GitHub API、DoH、资产下载）都只需要 GET，WinHTTP 自带系统代理、系统信任库、重定向、HTTP/1.1，约 200 行；`reqwest` + `rustls` 会多 1 MB 以上还要自己管证书。
- 反代域名几个月换一批，写死顺序必然过期；测速用真实 HTTP 而不是 ICMP，因为反代的瓶颈在 TLS 与回源。
- WinHTTP 的 TLS 只按 `WinHttpConnect` 的域名做 SNI 与证书校验，拿 DoH 的 IP 建连必然证书不匹配；要真把 DoH 当传输得自己实现 TLS 栈。
- 更新链路的每一步失败都要能解释清楚，所以状态是四段文字（检查/测速/下载/校验）直接显示在卡片上，而不是一个转圈。

**代价**：WinHTTP 跟着系统代理走，用户开全局代理时测出来的是代理速度（这不该回避）；DoH 依赖 Cloudflare 可达，不可达时退化成只看镜像测速。`/releases/latest` 在没有正式版时返回 404 是常态，此时退回 `/releases?per_page=15`、跳过草稿与缺资产的条目、按版本号取最大；匿名接口 60 次/小时限流也翻成人话。

---

## ADR-072 · 为 Vulkan / Linux / ARM64 留的抽象边界

**决定**：不再给 wgpu 包 HAL，不为着色器做 trait 抽象；切口放在**呈现**层——Phase 2 把 `present.rs` / `frame.rs` 里的 `HWND` 收进 `trait Presenter`、`FrameRenderer::render(hwnd, pos)` 拆成 `render()` + `present()`，倒影同批改成 GPU blit 或多画一遍镜像 layer；Phase 3 把六个 `*_win.rs` 一分为二（纯 egui 的 `ui/` + `platform/win32/window.rs`）；Phase 4 Linux 平台，AppBar 用 layer-shell 的 `exclusive_zone` 表达"让出屏幕边"。

**依据**：
- wgpu 已经是 HAL，再包一层只会把 backend 差异藏起来，出问题时更难查；WGSL 本身可移植，要改的只是参数载体。
- 实测把 `wgpu::Backends::DX12` 换成可控之后，同一个 `settings_shot` 在 DX12 与 Vulkan 下出图**逐像素完全一致**（642,960 像素，最大通道差 0），WGSL、compute、离屏渲染、回读四段本来就后端无关。
- 真正的移植成本在平台层：`nooksill-platform` 5081 行全是 Win32，`nooksill-gpu` 31 个文件里 18 个直接 `use windows::Win32`。同机设备开销 DX12 464 MB vs Vulkan 114 MB，但不因此切默认后端——Windows 上的呈现路径是 `UpdateLayeredWindow + DIB`，与 DWM 合成的一致性才是理由，省 350 MB 是代价不是目标。
- 倒影现在做在 DIB 上（`present::mirror_rows` 直接改 BGRA 行），换 swapchain 后这段代码不存在，不一起改则 Linux 上没有倒影。

**代价**：Phase 2 会让 `FrameRenderer` 的调用点全部改一遍（dock、settings、menu、四个弹层窗），机械但面广；Phase 3 是六个文件各 200–400 行的搬家，判据是**新文件里不该出现 `HWND` 以外的 Win32 类型**。ARM64 换 target 即可，前提是不写 x86 假设（目前没有）。

---

## ADR-073 · 模糊延迟：探针唤醒 + 脏列卷积，实验路径用时域色彩重投影

**决定**：
- 不推翻 800 ms 退避，另加 25 ms 一步的廉价探针：读屏幕 DC 上 20 个像素点（`GetDC(NULL)` + `GetPixel`，一次 < 0.1 ms），变色立刻唤醒全量抓屏，探针失效时 300 ms 兜底。
- 变化时 50 ms 跟随，两次抓屏至少隔 40 ms。
- 高斯只算脏列：源第 x 列变化只影响输出 `[x−r, x+r]` 列，`FrostFrame` 带变化列范围、WGSL 加 `x0` 并改列优先映射，输出纹理其余像素原样保留；丢帧时取脏列并集。
- 实验路径 `[appearance] FrostIllusion`（默认 0）开窗跑一次真高斯保留结构，之后用 24×16 低频色场做色彩重投影 + 90 ms 时间插值，只有色场平均差 > 18 且距上次刷新 > 300 ms 才重跑真高斯。

**依据**：
- 延迟不在卷积（GPU 两趟高斯只要 1.8 ms 提交），在静止退避最长 800 ms 与"每次变化都整幅 640×400 重算"，哪怕只有时钟那一小块在动。
- 直接把退避砍到 50 ms，空闲时单核常年 20 ms/50 ms = 40%，违背"空闲不提交"的产品承诺。
- 每帧用 IIR 近似大半径高斯仍有拖影，桌面从亮变暗时"慢半拍"更明显；面板 tint 只透出约 22% 的模糊层、高斯又抹掉高频，人眼察觉的主要是颜色与明暗，所以让颜色立刻跟上、只缓存不影响观感的结构。

**代价**：探针是抽样，理论上会漏掉 20 个采样点之外的细微变化（300 ms 兜底保证不会永久漏）；实验路径在窗口位置/形状骤变时结构最长滞后一次刷新间隔（≥300 ms）。脏列优化依赖输出纹理跨帧持久，`ensure()` 重建目标时必须强制全量，否则新纹理未初始化区域是黑的。开关是进程级 `AtomicBool`，将来若改为多实例或每窗口独立配置要换成显式传参。原高斯与 CPU 回退全部保留，关掉即回到原路径。

---

## ADR-074 · i18n 用「英文文案即键」的集中表，不用枚举键或外部语言包

**决定**：
- 文案查表集中到 `core::i18n`：`t(key)` 静态文案、`fmt(key, args)` 动态模板。`{0}`..`{9}` 占位让译文自己决定语序。
- **英文文案本身就是键**，同时是底层语言与权威键清单（`en.rs::TEXT`）。`zh_cn.rs` / `zh_tw.rs` 是各自独立的 `.rs`，按英文键排序、二分查找；缺项逐键回退英文，未登记的键也显示传入的英文，不会出现空串或键名。
- 语言是进程级 `AtomicU8`（`Language`）。启动时 `platform::locale::ui_language_id()` 读 Win32 `GetUserDefaultUILanguage`，由 `i18n::configure(tag, lang_id)` 与配置 `[general] Language` 合成；空 / `auto` / 未知 tag 跟随系统，不支持的语言落到英文。
- 加一条文案 = 调用点写 `t("English text")` + `en.rs` 登记 + `zh_cn.rs` 给中文。繁体表允许缺项。完整性由测试守：`en::TEXT` 有序无重复、翻译表只含已登记键、源码里每个调用点都已登记、下拉选项常量全部有键。

**依据**：
- 现有 UI 有 500+ 条文案。用强类型枚举键要维护「枚举 + 英文 + 中文」三份同长列表，新增一条必须同时改三处，且枚举本身会超过单文件 600 行的约定；英文即键把三份压成两份，漏登记由测试而不是编译器发现，但回退路径仍然可读。
- `core` 零依赖且被另外三个 crate 依赖，放这里不引入新 crate、不需要 `phf` / `fluent` / 运行时加载语言文件；排序数组 + 二分查找无分配、无锁，适合逐帧即时模式 UI。
- 全局语言状态与项目已有的 `MSAA_PREF` / `panel_style::sync_prefs` / `ILLUSION` 同构；设置界面本来就是每帧重画，切换语言只需把 `changed` 传回主循环同步一次，不需要把语言塞进每个页面的 `Ctx`。
- 动态模板若继续用 `format!("中文{}")`，译文无法改语序；统一 `fmt()` 后中文表也能重排占位符。
- 「用显示文案当命令标识」的起动台菜单改成 guard 比较（`_ if label == t("…")`），而不是把译文写进 `match` 模式——后者在 Rust 里既非法也无法跨语言。

**代价**：进程级语言意味着同一进程内不能每个窗口用不同语言（当前也不需要）；测试必须显式固定语言，否则断言会随宿主机区域漂移。窗口标题是 Win32 创建时的字符串，切换语言要给已打开的设置窗口补一次 `SetWindowTextW`。农历、节气与干支的名称属于文化数据（日历面板标签已本地化），控制台日志与诊断串不属于 UI，三者不随语言切换；繁体表有意只覆盖 49 条常用词，其余界面按约定显示英文，补齐只需往表里加行。

---

## ADR-075 · 按官方 API 语义收口文本、调度与回读，不做架构级重写

**决定**：
- 面板与起动台的文本截断统一到 `gpu::text`：`LayoutJob` + `TextWrapping::truncate_at_width` 一次排版，`painter.galley` 绘制；删掉 3 份逐字符重排。
- `FrameRenderer` 把 egui 的 `repaint_delay` 记成截止时间，`run_loop` 的「是否出帧」与 `wait()` 的「等多久」同时消费；完全隐藏时屏蔽残留期限。
- 两处 GPU 回读改用带 200 ms 超时的 `PollType::Wait`，且所有提前返回路径都 `unmap()`。
- 注释门禁覆盖 `*.wgsl`；控件 ID 盐不再使用翻译后的显示文案。
- **保持不变**：进程级 atomics（i18n / MSAA / panel style / illusion）、库 crate 的具体错误类型与主循环的 `Box<dyn Error>`、UI 只产出 `Command`、同步回读 + `UpdateLayeredWindow`、`illusion` 的线性 `p.t`、`lerp_to` 的 dt 驱动指数平滑。

**依据**（一手来源，按结论分组）：
- egui 0.37：`Painter::text` 内部会再排版一次，`galley` 画已排好的 `Arc<Galley>` → https://docs.rs/egui/0.37.0/egui/struct.Painter.html ；`TextWrapping::truncate_at_width` 单次 layout 内省略并置 `Galley::elided` → https://docs.rs/epaint/0.37.0/epaint/text/struct.TextWrapping.html ；`Id::unique` 是固定种子哈希、跨帧稳定，但 `Id::new` 已弃用 → https://docs.rs/egui/0.37.0/egui/struct.Id.html 与 https://github.com/emilk/egui/blob/0.37.0/crates/egui/src/id.rs ；`ViewportOutput.repaint_delay` 仍是 0.37 的正式字段 → https://docs.rs/egui/0.37.0/egui/viewport/struct.ViewportOutput.html ；`textures_delta` 顺序与 debug 断言 → https://docs.rs/egui/0.37.0/egui/struct.FullOutput.html 。
- wgpu 30：`PollType::Wait` 支持 `timeout`，`wait_indefinitely()` 无超时 → https://docs.rs/wgpu-types/30.0.1/wgpu_types/enum.PollType.html ；`Buffer::unmap()`「terminates the effect of all previous map_async operations」→ https://docs.rs/wgpu/30.0.1/wgpu/struct.Buffer.html ；回调触发与映射期独占 → https://docs.rs/wgpu/30.0.1/wgpu/struct.BufferSlice.html ；256 字节行对齐 → https://docs.rs/wgpu/30.0.1/wgpu/constant.COPY_BYTES_PER_ROW_ALIGNMENT.html 与 https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-getcopyablefootprints 。
- 呈现层：`UpdateLayeredWindow` 每帧整窗更新、窗口宜小 → https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-updatelayeredwindow ；`AC_SRC_ALPHA` 要求 32bpp 预乘 → https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-blendfunction ；DirectComposition 的代价与 Win10 起改荐 Windows.UI.Composition → https://learn.microsoft.com/en-us/windows/win32/directcomp/directcomposition-portal 。
- WGSL 注释语法（行注释与可嵌套块注释）→ https://www.w3.org/TR/WGSL §3.3；多行 `bytesPerRow` 256 倍数 → https://www.w3.org/TR/webgpu/ 。
- 架构：Rust 2024「Don't use globals」给出 atomics / OnceLock / Mutex 替代 → https://doc.rust-lang.org/edition-guide/rust-2024/static-mut-references.html ；`OnceLock` 是 write-once → https://doc.rust-lang.org/std/sync/struct.OnceLock.html ；atomics 定位 → https://doc.rust-lang.org/std/sync/atomic/index.html ；`pub(in path)` 语义 → https://doc.rust-lang.org/reference/visibility-and-privacy.html ；库/应用错误分层（C-GOOD-ERR、Rust Book ch9、anyhow 与 thiserror）→ https://rust-lang.github.io/api-guidelines/interoperability.html 、 https://doc.rust-lang.org/book/ch09-02-recoverable-errors-with-result.html 、 https://github.com/dtolnay/anyhow ；Command 模式即 Elm TEA 的 Cmd → https://guide.elm-lang.org/effects/ ；微软明言简单场景只采用有明确收益的技术 → https://learn.microsoft.com/en-us/windows/apps/develop/data-binding/data-binding-and-mvvm 。
- 算法：线性采样高斯需把 `src` 从 `array<u32>` 改成 texture+sampler 才能获益 → Intel https://www.intel.com/content/www/us/en/developer/articles/technical/an-investigation-of-fast-real-time-gpu-based-image-blur-algorithms.html 与 Rastergrid https://www.rastergrid.com/blog/2010/09/efficient-gaussian-blur-with-linear-sampling/ ；compute+LDS 未必更快 → https://lisyarus.github.io/blog/posts/compute-blur.html ；时域复用的 ghosting / 闪烁与邻域 clip → https://dl.acm.org/doi/fullHtml/10.1145/3681758.3697996 、 ARM SIGGRAPH 讲义；固定 lerp 的帧率偏差与 `1-exp(-k·dt)` → https://lisyarus.github.io/blog/posts/exponential-smoothing.html 、 https://tront.xyz/lerp 。
- 明确否决：`lerp_to` 已用 `1-(1-k)^(dt/16.67)`，改 `1-exp(-k·dt)` 属重复劳动；`illusion.p.t` 已由真实 dt 线性推进且以 `t>=1.0` 停止，改指数形式会渐近不到 1.0、导致永不停止重绘；异步/双缓冲回读与 DComp+swapchain 需重写 `Offscreen` 生命周期、帧序与倒影绑定，而小窗口同步回读常 1–2 ms，收益不足。

**代价**：文本省略由 egui 决定，断字位置可能与旧的逐字符实现略有差异（已用 `panels_shot` 7 张出图核对）；200 ms 回读超时在驱动异常时丢一帧、下帧重试，取代无限挂起；egui 请求重绘期间会开启 1 ms 定时器精度，功耗略升，空闲仍为零帧。保持同步回读意味着 UI 线程仍有每帧一次阻塞点，若将来出现持续 60 fps 全屏动画或改动 illusion 的时间参数化（破坏重绘终止条件），必须重新评估异步化；保持全局 atomics 意味着多实例场景需重新设计配置同步。

---

## ADR-076 · 翻译表分段存储，编译期拼回单一公开切片

**决定**：
- `en.rs` / `zh_cn.rs` 只留骨架；英文键与简体译文按字母顺序分到 `en/{first,second}.rs`、`zh_cn/{first,second}.rs`，每段约 300 行。
- 两个骨架用 const 块把分段拼成**单一** `TEXT` 切片；`lookup`、`has_key`、完整性测试与所有公开路径不变。
- 不用 `include!` 注入数组元素，也不把查询改成分段二分。

**依据**：
- 规模门禁把生产 `.rs` 限在 600 行，`en.rs`(599) / `zh_cn.rs`(592) 已贴线，新增一条文案即失败；放宽门禁或加白名单会让规则失去意义（ADR-075 已拒绝同类做法）。
- rustc 实测：`const X: &[&str] = &[include!("frag.rs")];` 且片段含多个逗号分隔项时报 `error: include macro expected single expression in source`（`incomplete_include` 默认 deny）。
- 分段二分要改 `Language::table()` 的返回类型，波及 `mod.rs`、`tests.rs` 与多个断言；const 块只动两个骨架文件。
- Rust const 上下文支持 while 循环与数组索引，拼接在编译期完成，运行期零分配、零额外查找。

**代价**：const 块在编译期复制约 600 个静态引用，编译开销可忽略，但骨架不如单个字面量直观；新增键必须放进正确的字母段，顺序由 `i18n::tests` 的有序性断言守住。若某一段再逼近 600 行，继续按字母细分即可。

---

## ADR-077 · 坐标只在边界转换，显卡判断只用结构化字段

**决定**：
- `Dock` 内部统一使用逻辑轴 `(u,v)`：Win32 的窗口像素在 WndProc、`DockDropTarget`、`cursor::client_pos` 三处边界经 `Dock::logical_point`（`layout::to_logical`）转换；反过来所有屏幕/窗口矩形经 `map_rect` 输出。烟雾光标是唯一需要窗口像素的消费者，用 `window_point` 转回。
- 删掉 `drop_index_at` 里「横排取 x、竖向取 y」的窗口坐标分支，四边统一用逻辑 `u`；`group_under` 把逻辑点转成窗口点再与 `icon_rect` 比较。
- 启动时设备创建读取 `[Graphics] Adapter`（`Gpu::new(&dock.cfg.adapter)`），不再硬编码空串。
- 软件适配器由 DXGI `DXGI_ADAPTER_FLAG_SOFTWARE` 位判定，不再匹配厂商/驱动名；名字匹配失败时按 PCI `(vendor, device)` 兜底；`Selection::Pinned` 保存配置名，`matches_config` 只比配置是否变化。

**依据**：
- `layout::map_rect` 与 `to_logical` 是互逆契约，`core/layout/tests/metrics.rs::edge_mapping_roundtrips` 四边验证；此前 `to_logical` 在主程序中零调用，导致靠左/靠右时鼠标窗口像素被当成逻辑轴，命中、放大、拖放、弹窗锚点整体错位。新增 `dock/tests/hit.rs` 的四边往返与矩形转置断言。
- Microsoft Learn：`DXGI_ADAPTER_FLAG_SOFTWARE = 2` 表示软件适配器，`DXGI_ADAPTER_DESC1.Flags` 是该类型的成员 → https://learn.microsoft.com/en-us/windows/win32/api/dxgi/ne-dxgi-dxgi_adapter_flag 、 https://learn.microsoft.com/en-us/windows/win32/api/dxgi/ns-dxgi-dxgi_adapter_desc1 。名字字符串不是稳定标识（不同驱动、语言、后端会变）。
- wgpu 30 `AdapterInfo.vendor/device` 是后端特异的 PCI id，`device_type` 是结构化设备类型 → https://docs.rs/wgpu-types/30.0.0/src/wgpu_types/adapter.rs.html 。DXGI 与 wgpu DX12 后端都以 PCI id 标识同一块硬件，故可做名字之外的稳定匹配。
- Win32 鼠标 `LPARAM` 低/高 16 位是有符号 `i16`（`MAKEPOINTS`），`SetCapture` 拖出窗口时必须按有符号解析，否则得到 65535。

**代价**：所有新增输入入口都必须先转换坐标，漏一处就回到旧 bug；`physical_xy` 改为有符号后菜单窗口也受影响（正向修复）。PCI 兜底只在名字匹配失败时才枚举 DXGI，启动多一次同步枚举，且在非 DX12 后端（Vulkan/GL）id 表示可能不同，名字匹配仍优先。独显/核显分档仍依赖专用显存阈值——DXGI 没有设备类型字段，这一档只影响 UI 排序与标签，不参与设备选择。

---

## ADR-078 · 热键做成配置，其余经验值只具名化

**决定**：
- `[Hotkeys] Toggle` 存全局显隐组合，默认 `Ctrl+Alt+D`。`core::hotkey::Hotkey` 是零依赖的表驱动解析器（修饰符位 + 虚拟键码），`[Settings] Hotkey` 仍是 0/1 开关。
- `platform::hotkey::GlobalHotkey` 用 RAII 拥有注册；`App::sync_global_hotkey` 在配置变化时重绑，成功即时生效、失败回滚到旧组合并只提示一次。`Drop` 负责注销。
- 设置页 General 提供文本输入，合法才写回 `Config`。新增 4 条 i18n 键，删除写死组合的旧文案。
- 其它逻辑类硬编码只改成具名常量、不改数值：`layout::metrics` 的缩放/标签/侧边预留 7 项、`platform::gpu` 的显存阈值、`frame::render` 的 illusion 重绘间隔。实现不变量（256 对齐、4096 描述符预算、`WM_APP` 号段、Win32 常量）保持原样。

**依据**：
- Win32 `RegisterHotKey` 用 `MOD_*` 位与虚拟键码标识组合，同一 `(hwnd, id)` 只能绑定一个；因此解析层用结构化字段而非字符串，重绑必须先注销再注册。
- 组合会被其它进程占用，注册失败不能让 Dock 失去快捷键，故 rebind 需要回滚路径（参考 `Gpu::Selection` 的回退语义）。
- C 版 `[Settings]` 的 76 个键是一一对应的不变式；Rust 独有设置沿用 `[Graphics]` 的独立段做法，不污染那张表。
- 把每个经验数字都做成 ini 项会显著增加配置面与迁移成本，而用户无法有意义地调整「标签气泡预留 34 px」这类值；具名常量足以让代码可读、让门禁守住，代价更小。

**代价**：热键组合是字符串配置，需要解析与回退逻辑（已用 4 条单测 + ini 往返测试守住）；新增按键名要同时更新 `NAMED_KEYS` 与文档。运行时重绑失败时 `hotkey_applied` 仍标记为已应用以避免每帧重试，用户需再次修改才会重试。老 ini 没有 `[Hotkeys]` 段时静默使用默认组合。提交信息规则同时改为纯 ASCII 英文（commit-msg 钩子 + CI），历史提交不重写。

## ADR-079 · 显示器序号是唯一真源，几何按显示器现算

**决定**：
- `[Settings] Monitor` 参与引导：工作区、`AppBar` 预留矩形与 DPI 都按该序号取（`work_area` / `monitor_rect` / `monitor_dpi`），序号越界或对应显示器已拔掉时回退主屏并打一行日志。迁移用 `system_dpi()`（旧值就是按它写的），Dock 自身缩放用目标显示器 DPI。
- `App::sync_monitor` 在 `cfg.monitor` 变化时重算工作区、DPI 与预留，并置脏；`step_relayout` 除尺寸外还比较原点，尺寸不变的换屏也能移动窗口。
- 弹窗按锚点所在显示器钳制：新增 `display::monitor_at` / `work_area_at`，日历与控制中心共用 `widgets::anchor` 的几何。
- 没有锚点的居中面板（设置、启动台、便签、分组、计时器、资源监视）读 `display::target_work_area()`；Dock 在引导与换屏时 `set_target_work_area` 发布，未发布时等于主屏工作区。
- `WM_DPICHANGED` 与 `WM_DISPLAYCHANGE` 只自增 `Dock.geom_epoch`，由同一个 `sync_monitor` 重算；`WM_DPICHANGED` 不接受系统建议矩形。

**依据**：
- `GetDpiForMonitor` 对 per-monitor-v2 进程返回「用户为该显示器设置的真实 DPI」，而 `system_dpi()`（屏幕 DC 的 `LOGPIXELSX`）只回答主屏；混合缩放多屏下后者会让 Dock 在 150% 屏上按 100% 绘制。微软文档同时说明该 API 在非 PMv2 线程上语义不同，故只用在本进程（已 `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`）内。
- 面板原来各自 `work_area(0)` / `centered_origin`（5 份副本）：换屏后弹窗落到主屏，是「设置可见但无效」的同一类缺陷。锚点已在手上，用它定位不需要把配置索引穿透到每个窗口。
- 居中面板没有锚点，而「本进程的 Dock 在哪块屏」本质是进程级事实（一个进程只跑一个 Dock），用一处发布/读取比给 6 个窗口各加字段更少出错；未发布时回退主屏，与改造前行为一致。
- `AppBar` 预留是系统级注册，换屏必须重新 `ABM_SETPOS`，否则旧屏一直少一条空白；`reserve_space` 把「要不要预留」与「按哪块屏预留」合成一处，引导、换屏、改边共用。

**代价**：`Monitor` 序号是易失索引（插拔显示器会改变它），越界只能回退主屏而不是记住具体设备；`target_work_area` 是进程级可变状态，测试里改它必须复原（已如此）。`WM_DPICHANGED` 故意不采用系统建议矩形（栏体尺寸由 `cfg` 决定），改为自增 `geom_epoch` 触发重算；`WM_DISPLAYCHANGE` 同样用这个计数器，因此分辨率/缩放/插拔都走同一条重算路径。

## ADR-080 · 栏体磨砂用整窗抓屏，靠「窗口排除出捕获」拿到真实背景

**决定**：
- 栏体与弹出面板共用一条抓屏管线（`frost::Live`），但页面不同：面板在打开时抓一次再持续跟随，栏体由 `App::step_frost` 按 `BgMode::Frost` 常驻开关，全屏或完全隐藏时停线程。
- `Spec.corner_pt = 0`：栏体的圆角由几何网格自己裁，纹理保持方形。
- 新增 `frost::Backdrop { tex, win }` 与 `dock::chrome::rounded_frost`：每个条形板件（栏体、合并胶囊、每张小组件卡片）各自铺一层，UV 取「自身窗口位置占整窗的比例」。
- 背景层「整窗铺底」由 `FrameRenderer::frost_whole` 控制，默认开（面板即窗口）；栏体在 `bin/dock/boot.rs` 里启动时设成关，只剩下按件绘制。
- 线程运行期间窗口 `WDA_EXCLUDEFROMCAPTURE`，关闭磨砂立刻恢复 `WDA_NONE`。

**依据**：
- 抓屏 API（`glass-backdrop` 的 `capture_behind_pct`）只按窗口客户区 BitBlt 屏幕 DC，拿到的就是「这一块屏幕上现在显示什么」。窗口在抓屏范围内且不被排除时，抓到的是自己——`x ← blur(0.6·tint + 0.4·x)` 的不动点就是纯色，磨砂等于失效。Windows 没有第二种「读窗口背后」的接口，所以排除是必须项而不是优化。
- 纹理铺满整窗是面板的做法（窗口即面板），栏体不是：窗口上边有缩放溢出与标签气泡的留白、下边有倒影边距，铺满会把它们一起磨砂，出现一圈方形雾块。按比例取 UV 后一块纹理可以服务任意多个板件，且换边、换尺寸、换 DPI 都不用重建。
- 铺底那层是「退出制」而不是删掉：`draw_frame` 里那句 `painter().image(id, ui.max_rect())` 是面板的背景层，删掉面板就没底了。分叉必须显式写在渲染器上，否则第一版只改了按件网格、铺底仍在，屏幕上依旧是「磨砂覆盖整个操作区」。`backdrop_sheet_is_opt_out` 用同一张不透明背景层量整帧 alpha（开 = 255，关 = 0）守住这条分叉。
- 磨砂半径改成每帧 `set_frost_spec`，不重启线程：`Blur` 是滑块，逐帧重启线程会在拖动时反复建线程。`GpuBlur::ensure` 本来就按半径判断重建，换半径下一帧自然是全幅重算。
- 出帧由「抓到新帧」驱动（`Live::has_frame`），而不是定时器：桌面静止时抓屏线程退避且不发帧，栏体就不出帧，`NOOKSILL_FPS` 实测 0 帧/秒。

**代价**：磨砂开启期间（默认 `fill=2`）窗口被排除出捕获，栏体不出现在截图与录屏里。用户拍屏报 bug 需要先临时把「填充」改成渐变（设置页即时生效，`step_frost` 会同时撤销排除），或直接改 `fill=1`。面板早就是这个行为，只是在面板上不易被察觉；栏体常驻，影响更明显，因此写进 `CONFIG.md` 与完成报告。另外抓屏线程在光标划过栏体时会被像素探针唤醒（栏体自己也在变），最多每 40 ms 一次抓屏，代价与面板悬停时相同。

---

## ADR-081 · 同进程多窗口共用一条线程时，交互窗口优先出帧

**决定**：
- `pump()` 只把**发给栏体窗口**的消息当「有新消息」（`msg.hwnd == own`）；其余窗口的消息只打断 `MsgWaitForMultipleObjectsEx` 的等待，不给栏体置脏。
- egui 的 `repaint_delay == 0`（连续重绘）按显示器刷新间隔节流（`perf::vsync_interval_ms`，窗口创建时取一次并缓存），一刷新一帧。
- 设置窗口处于连续动画时（`SettingsWindow::animating`：上一帧要立即重绘且还有待办），主循环这一轮**不画栏体**；`wait(yielded)` 同时把烟雾的 1 ms 唤醒关掉。交互一停，栏体立刻恢复原来的节奏。

**依据**：
- 两个窗口属于同一进程、同一条 UI 线程、同一个 wgpu 设备与队列。栏体为了烟雾每帧都在画，实测一帧 10.8 ms、86 帧/秒；设置窗口一帧只要 4–6 ms。两个都画时一轮 15.4 ms，帧间隔在 5 ms 与 16 ms 之间来回跳，这就是「设置界面卡顿」的实测根因，不是 UI 代码慢（整页 egui 只要 0.2 ms，见 `settings_bench` 那次量测）。
- 「尽快」在 60 Hz 屏上的实际含义是每显示一帧画三帧：实测 150 帧/秒、单核 ~90%，画面还是 60。按刷新节流把同样的观感压到 ~30% 单核，并让出时间片给栏体。
- 输入发到设置窗口却让栏体重画，是 `pump()` 的语义错位：`Pumped::Frames` 本来表示「栏体有新消息」。改按 `hwnd` 过滤后，打字/拖动期间栏体从 87 帧/秒降到 1 帧/秒。
- 让渡只在连续动画期间发生：光标闪烁、一次性刷新不算，栏体的烟雾因此不会因为「点了一下输入框」而停住。

**代价**：在设置窗口里拖动或悬停期间，栏体的烟雾会停在原地（窗口大部分被设置窗口挡住，实测交互结束当秒恢复 86.8 帧/秒）。另外设置窗口的连续重绘被限制在一个刷新周期，拖动时的跟随延迟上限从 ~6 ms 变成 ~17 ms —— 换来的是稳定的帧间隔，而不是长短交替。节流值取的是 DWM 报告值，高刷屏上自动变短；若某台机器 `DwmGetCompositionTimingInfo` 失败则回退 16 ms（与既有 `perf::vsync_interval_ms` 一致）。

---

## ADR-082 · 更新通道由用户显式选择，元数据只发一次条件请求

**决定**：
- `[advanced] UpdChannel`（0 稳定 / 1 测试）是唯一通道判据，不再由「本机是不是 debug 构建」推断。`dev` 滚动预发布属于测试通道，`v*` 正式发布属于稳定通道。
- 只请求一次 `GET /repos/{owner}/{repo}/releases?per_page=15`，`per_page` 固定；本地按 `draft` / `prerelease` 分流。稳定通道取最高的非预发布；测试通道优先取预发布，没有才回退稳定版。
- ETag 持久化到 `NookSill.releases.cache`，每次带 `If-None-Match` 原样回传；`304` 复用缓存的响应体。`x-ratelimit-reset` / `retry-after` 翻成「约 N 秒后重试」，不盲目重试。
- 校验锚点是 API 返回的 `assets[].digest`（`sha256:<hex>`），`.sha256` 资产只作降级；`state != uploaded` 的资产不参与选择。

**依据**：
- 官方定义 `/releases/latest` 是 "most recent non-prerelease, non-draft release, **sorted by the `created_at` attribute**"，而 `created_at` 是 "the date of the commit used for the release, and not the date when the release was drafted or published"；它既不能当版本号最大的依据，也覆盖不了只有预发布的窗口。
- 官方措辞："Making a conditional request does not count against your primary rate limit if a `304` response is returned and the request was made while correctly authorized with an `Authorization` header." 该承诺带认证限定，所以未认证客户端仍按低频（每天一次）使用，不把 304 当无限轮询许可证；"A different page size, page number, or filter produces a different response with a different `etag`" 要求 `per_page` 固定。
- 官方 2025-06 公告："GitHub now automatically computes and displays SHA256 checksums (digests) for all uploaded release assets. These digests are generated at upload time, immutable." 摘要与元数据同源，镜像只做字节搬运。
- 本项目的 `dev` 构建号与稳定版共用三段版本号（`2.0.0` vs `2.0.0-12-abc1234`），纯版本比较会让测试通道反而选中稳定版；因此 `pick` 按通道分槽、`is_offered` 在测试通道比 dev 构建号。

**代价**：ETag 缓存与上次成功的镜像前缀会写两个小文件到 exe 同目录；便携模式下它们跟着程序走。测试通道在 dev 构建与正式版三段号相同时按构建号判断，"从稳定版切到测试版"会收到一个版本号看起来更低的文件 —— 这是通道切换而不是升级，界面文案用「测试版」而非「新版本」区分。

---

## ADR-083 · 自动更新静默替换，弹窗只是默认提示路径

**决定**：
- `UpdAuto=1` 时后台检查 → 自动下载校验 → 写 `NookSill.update.marker` → 进程正常退出后由 `cmd` 脚本 `move /Y`，**不**自动重启、**不**弹窗；下次手动启动就是新版本。
- `UpdPrompt=1`（默认）且 `UpdAuto=0` 时，打开设置界面弹出居中圆角弹窗；「稍后」关掉、「不再提示」把 `UpdPrompt` 写 0。每次重新打开设置窗口重置一次提示机会。
- `UpdAuto` 优先于 `UpdPrompt`；`UpdChk` / `UpdLast` 从「只存不用」改为启动时按 UTC 天数检查一次。
- 手动「重启并更新」仍走原来的 `apply_and_restart`（退出后 move + start）。

**依据**：
- Windows 上正在运行的 exe 被系统锁住，无法原地覆盖；`MOVEFILE_DELAY_UNTIL_REBOOT` 只对管理员进程可用，项目不提权。退出后由外部脚本 move 是唯一不需要提权的路径。
- 「静默下载、下次启动替换」是用户明确选定的策略：不打断当前会话，也不弹窗。
- 弹窗的按钮只产出 `Command`，替换、写盘、重启都在主程序；`settings` 保持无副作用，kittest 仍可断言。
- `UpdChk` / `UpdLast` 在 `PORTING.md` §7.1 已入库但「只存不用」，设置页一旦暴露开关就必须有消费者，不能留空壳。

**代价**：自动更新到用户下次启动之间有一段时间仍跑旧版本；如果进程被强杀（不经过正常退出路径），staged 文件会留到下次启动但不会自动安装，需要用户再触发一次检查。marker 校验会在任何替换前重算 SHA-256，被篡改的文件直接丢弃。

---

## ADR-084 · 设置界面用二级标签复用导航栏，Dock 预览留在纯 UI 层

**决定**：
- 一级导航 6 项（常规 / Dock 栏 / 性能 / 内容与图标库 / 更新与网络 / 关于）。打开分组时 `SettingsState::sub` 接管：导航栏临时渲染该组的内容标签，底部固定「< 返回」；右侧内容区顶部渲染实时预览 Dock，下面是当前标签的原页面。
- `Page` 仍是 14 个内容页的枚举，一个页面只有一个渲染函数；`normalize_nav` 保证直接设置 `page` 也会落到正确的分组。`NavItem::PRIMARY` 与 `NavGroup::tabs()` 是唯一的导航数据源。
- 预览 Dock 是 `pages/preview.rs` 的纯 egui 绘制，每帧读 `Config`；不碰 wgpu、不建窗口、不做副作用。
- 通用 `Modal` 只承载字符串与 `Command`；弹出时对整窗叠半透明遮罩与散焦光晕，`settings_win::shell` 再叠一层柔化底色。

**依据**：
- 一级页持续增加会撞上 `MAX_LABELS` 的溢出问题，而右侧内容区在 720 高的窗口里还有余量；二级标签复用导航栏是「不新增一列」前提下提高承载性的唯一办法。
- `nooksill-settings` 刻意不依赖 wgpu（ADR-003），预览若走真实 `FrameRenderer` 会打穿 crate 边界、让 kittest 需要 GPU；纯 egui 的示意栏体每帧读取同一份 `Config`，与「改滑块下一帧栏体就变」是同一条数据链。
- ADR-049 的两列手工切分、`available_rect_before_wrap()` 起点、卡片撑满宽度等约束全部保留；kittest 的矩形契约只把「点一级标签」改成「点分组再点标签」。
- egui 没有帧后模糊器，做真高斯需要两趟渲染并把设置窗口拆成纹理；为一次提示引入 GPU 后处理不划算。

**代价**：预览是示意而非像素级复刻（图标是色块，渐变用窄条近似，磨砂用低对比雾层），不能当截图验收依据；像素级回归仍走 `examples/settings_shot.rs`。遮罩 + 柔化不是真高斯模糊，是视觉上的失焦近似。二级模式下顶部预览固定占 176 逻辑点，滚动区比一级页矮。

---

## ADR-085 · 公开仓库只留源码，非源码内容本机私有化

**决定**：
- `docs/settings-prototype.html`、`_c.bmp` 与 `dist/` 产物副本移到 `D:\work\MiniDock-private\`，`git rm --cached` 取消追踪，`.gitignore` 补 `/docs/`、`/_c.bmp`、`*.bmp`；`CONTRIBUTING.md` 第五节与 `ARCHITECTURE.md` 的引用同步更新。
- 公开仓库保留 `crates/`、`Cargo.toml/lock`、`scripts/`、`.github/`、`assets/`、LICENSE 与必要的开源文档；Release 资产与 CI 发布流程**不变**。

**依据**：
- 用户要求「GitHub 仓库里面只存放源代码，其他内容移到别的地方并且是私人不开放状态」；设计稿、离屏截图与打包产物都不是源码，也没有公开价值。
- 应用内更新器匿名读取公开 Release 的 exe 与 `.sha256`。GitHub 官方明确 "Never include your app's client secret in client-side code or in code that runs on a user device"，所以发布资产不能整体迁到私有仓库；把「仓库内容」与「发布产物」分开是唯一不破坏更新链路的切法。
- `dist/` 本来就由 `scripts/package.sh` 每次重新生成，本地保留一份不影响「仓库只放源码」。

**代价**：`docs/settings-prototype.html` 不再随仓库分发，新机器克隆后要拿到视觉基准需要另外复制私有目录；CHANGELOG / DECISIONS 里指向它的历史条目保留原样（历史事实不改）。

---

## ADR-086 · 工具链不锁版本，靠「本地与 CI 同步升级」守住 lint 一致性

**决定**：
- `rust-toolchain.toml` 继续只写 `channel = "stable"`，CI 继续用 `dtolnay/rust-toolchain@stable`，两边都不钉具体版本号。
- 每次 Rust stable 发版后，先 `rustup update stable-x86_64-pc-windows-msvc` 把本机对齐，再跑 `./scripts/build.sh --gate`，确认 `-D warnings` 在新 lint 下仍全绿，然后才推送。
- `BUILD.md` §8.5 固化这个顺序；`rustc --version` 与 CI 日志版本不一致是诊断漂移的第一线索。

**依据**：
- CI 的 `gate` job 与本地 `--gate` 跑同一批脚本（注释 / 规模 / 提交信息 / `fmt` / clippy / 测试），但**编译器不同时这批命令的结论不可比**。1.99.1 → 1.100 连续两次出现「本地全绿、CI 挂」：先 `needless_range_loop`（`layout/metrics.rs`），再 `needless_bool`（`bin/dock/render.rs`）。
- 锁死版本能消除漂移，但会让 MSRV 与安全更新长期滞后，也违背本项目「跟随依赖下限、`rust-version` 随 egui 走」的既有约定；锁版本的维护成本比升级时多跑一次门禁更高。
- 修复方式都只是把写法改成 lint 建议的惯用形式（迭代器、单个布尔表达式），没有用 `#[expect]` 压掉新 lint，代码本身也更好读。

**代价**：Rust 上游发版后到人工升级之前，存在一段「本地旧、CI 新」的窗口，期间的 push 可能变红。Cargo 1.100 还会对未使用的 `[workspace.package]` 字段与 workspace 依赖报 manifest 警告——本轮顺手删掉了 `authors` / 空 `repository` / 未被继承的 `nooksill-gpu` 路径依赖。

---

## ADR-087 · 不实现顶部状态栏，`Sb*` 键只作上游兼容保留

**决定**：
- 上游 C 版的顶部状态栏（`StatusBar` 开关 + `Sb*` 12 个键、约 165 行 `SbGeom` / `SbDraw` / `SbAppBar` 等）**不移植**，也不再挂在 Backlog 上。
- `keys.rs` 里的这些键**不删除**，`key_query.rs` 仍列出（设置页不显示），ini 里的值原样保留；代码永不读取。
- `PORTING.md` 的键表、Backlog 与两处"下一步建议"都标注「决定不做（ADR-087）」。

**依据**：
- 它是独立窗口 + 第二个 AppBar 预留 + 弹出层 + 九个子开关，属于新组件而不是补丁。Dock 条带上的小组件（`TrayW` / `WMerge` 已落地）已经承担同样的展示需求，再开一条展示面没有明确收益。
- 第二个 AppBar 会让一个应用同时占住屏幕顶部与边缘两处工作区，与既有纪律冲突：本项目一贯不替用户改全局状态（同一节里已经据此拒绝了接管任务栏）。
- 删键的收益接近零、代价却是真实的：老 ini 里的值会在下次保存时消失，而它们对用户本来就没有效果；保留还能让人读懂从 C 版带过来的配置。

**代价**：`StatusBar` / `Sb*` 成为永久死配置，读 ini 的人可能误以为它们有效——所以键表、Backlog、ADR 三处都写明"不实现"。若将来真的要第二条展示面，需要重新评估 AppBar 预留与"开状态栏就清空条带小组件"（上游是 `g_wn = 0`）这两处，而不是从这个 ADR 直接复活。

---

## ADR-088 · 组件面板改用「声明式注册表 + 运行时绑定」，不换 UI 框架

**决定**：
- 不引入 eframe / winit / 新的 GUI 框架，也不做 ADR-075 否决的架构级重写；egui 0.37 + 自持 Win32 消息循环 + wgpu 离屏呈现保持不变。
- 新增 `core::config::panel`：一个 `REGISTRY` 描述七个面板（身份、锚点卡片、旧定位、是否可覆盖），`Placement`（跟随组件 / 屏幕居中 / 自动）与 `Backdrop`（跟随栏体 / 纯色 / 渐变 / 磨砂）是纯数据，`Prefs` 负责「逐组件覆盖 → 全局策略」的解析。
- 新增 `gpu::widgets/framework`：`prefs` 每帧发布进程级策略、`placement` 是纯几何、`runtime` 负责 Win32 定位与抓屏层的绑定/释放。七个面板只声明 `PanelKind`，共用 `PanelStyle::paint_frame`。
- 新增 `PanelPos` / `PanelPosOverride` / `PanelBg` 三个键（追加到 `NUMERIC_KEYS` 末尾，`Key::EXTRA` 读写），设置页「组件弹窗」同轮暴露全局下拉、六个逐组件下拉与三个细粒度滑条；键与消费者在同一轮落地，不留空壳。
- 编辑对话框（模态、按光标定位）不参与位置策略，沿用 `PanelStyle` 材质但不挂实时抓屏；`GroupPos` 仍只是上游兼容键，不复用，避免两套语义互相覆盖。
- 抓屏失败必须降级：检查 `renderer.frost_on()`，失败即释放抓屏层并 `allow_capture`，退回不透明底色；窗口尺寸变化后重新抓一帧，不重启抓屏线程。位置与背景的设置改动只在**下次打开面板**时生效，不做运行期重定位。

**依据**：
- 定位逻辑原先分裂成四份：`widgets::anchor`（日历 / 控制中心）、`display::centered_on_target`（计时器 / 资源 / 速记）、应用组与速记各自硬算「上方居中」、编辑弹窗按光标。加一个「位置可选」开关若逐面板改，会得到七份策略与七份钳制规则，且换屏 / 换边时各自漂移（ADR-077 / ADR-079 已各修过一次）。
- 背景模式原先只作用于栏体：面板的 `FrameRenderer` 从未 `start_live_frost`，`PanelStyle` 只按 `frost_on()` 切换底色透明度，纯色 / 渐变 / 磨砂三态对弹窗并不完整。用户要求「完整支持背景模式」，缺的是抓屏绑定与面板绘制两处，而不是换渲染后端。
- 策略放 `core` 是依赖方向决定的：`settings` 与 `gpu` 都要读写它，`core` 零 Win32 依赖使策略与覆盖位编解码能无头单测；运行时留在 `gpu` 则守住「一个 Device、UI 线程独占纹理注册」（ADR-066）。
- 静态面板（日历 / 控制中心）把 `next_repaint` 推到未来以满足不变式 10，所以 `due()` 必须并入 `frost_pending()`，否则实时磨砂停在开窗那一帧——这与 ADR-080「换帧由 `Live::has_frame` 驱动」是同一条约束，不需要定时器。

**代价**：
- 默认 `PanelPos=0`（跟随组件）改变了计时器 / 资源 / 速记原先「一律居中」的行为；要恢复旧观感需在设置页把对应组件单独设为「屏幕居中」，或用 `PanelPos=1` 一键全局居中。
- 磨砂面板与栏体一样被 `WDA_EXCLUDEFROMCAPTURE` 排除，截图 / 录屏里看不到；这是 Windows 读「窗口背后」的固有代价（ADR-080），只能靠切回纯色 / 渐变规避。
- 每个开着的磨砂面板多一条抓屏线程与一次 GPU 模糊；面板互斥打开，且静止桌面退避、无帧不出帧，代价可控但真机尚未测帧时间。
- 逐组件覆盖用 12 bit 打包在一个 ini 键里，比「七份散装几何」紧凑，但直接读 ini 不直观；设置页是唯一推荐入口，`CONFIG.md` 登记位序。
- `PanelPos` / `PanelBg` 改动要收起再打开面板才生效；已打开的面板不重新定位、不重绑抓屏层，避免每帧比对配置与反复启停抓屏线程。

---

## ADR-089 · 组件弹窗默认预加载，以启动时间换首次点击延迟

**决定**：
- 新增 `[widgets] PreloadPanels`（`Key::Numeric(122)`，默认 1）。启动时调用 `App::preload_panels()`，预先创建六个面板的隐藏窗口与 `FrameRenderer`：日历、控制中心、资源监视器、计时器待办、速记、应用组。
- 预加载只填 `None` 的 slot，与懒加载共用同一批 `Option<Pin<Box<...>>>`；创建失败只记一行诊断并留空，点击路径照常补建，不阻断启动。
- 编辑对话框（模态、按光标定位）、起动台与设置窗口不预加载。开关在设置页「组件弹窗」卡片最上方。
- 运行中把开关从 0 打开会立即补建；从 1 关闭不销毁已创建的窗口，下次启动才回到懒加载。`reset_panels_for_scale()`（DPI / 换显示器）销毁面板后本会话同样回到懒加载。

**依据**：
- 首次点击的延迟不在布局或数据，而在 `new()`：`RegisterClassW` + `CreateWindowExW` + `FrameRenderer::new`（CJK 字体图集、wgpu 管线、MSAA 离屏纹理、DIB）。六个 slot 原本全部标注「created lazily」，每个组件第一次点都要付一遍这笔成本。
- 预加载不触碰渲染管线、消息循环与 `UpdateLayeredWindow` 呈现路径，符合 ADR-075「不做架构级重写」；它只是把同一个构造函数提前调用，因此打开路径零改动，回归面最小。
- 逐个 `match` 而不是整体 `?`：控制中心要建 COM `Audio`、应用组要起自己的 `IconLoader` 线程，任何一项在某些会话里失败都不该让 Dock 起不来。
- 开关默认开是用户明确要求；保留关闭档是为了低内存场景与「启动要快」的取舍，也便于 A/B 对比首开耗时。

**代价**：
- 六个 `FrameRenderer` 常驻，各自的离屏纹理、DIB 与 egui Context 会推高常驻内存与显存，`README.md` 记录的 111 MB 基线不再适用；启动时间变长。真机数字尚未实测。
- 应用组的图标线程、控制中心的 COM 音频接口从启动就存在，而不是等到用户用到它们；空闲时不抓屏、不出帧的性质不变（`due()` 仍由事件驱动）。
- 关闭开关不立即释放已建窗口：运行中销毁 `Pin<Box<...>>` 会连带销毁 HWND，若某个面板正打开则直接消失。选择「下次启动生效」而不是引入一套可见性判断。
- DPI 变化后本会话回退懒加载，理论上会再遇到一次首开延迟；换显示器是低频操作，不值得为此在 `reset_panels_for_scale()` 里重建六个窗口。

---

## ADR-090 · 组件侧不读盘：ini 与主题状态在启动时解析一次

**决定**：
- `boot` 在 `Ini::load` 之后一并解析 `[Tool]` 为 `ToolState`，存进 `App::tool_state`；预加载与计时器懒加载都从这份内存副本 `clone()`，不再各自 `Ini::load`。
- 预加载的暗色判定改用主循环已缓存的 `system_dark`，不再调 `theme::is_dark()` 读注册表。
- 计时器写盘（防抖提交）与 DPI 销毁面板前把 `ToolWindow.state` 同步回缓存，保证面板重建不丢状态。
- 组件交互路径保留零磁盘读；配置导入 / 导出仍按需读盘（用户主动、低频），不动。

**依据**：
- ADR-037 与架构第六节规定 UI 线程只做 `try_recv`、阻塞调用全在工作线程；上一轮预加载为了拿 `[Tool]` 在 `run()` 开头同步读了整份 UTF-16 ini，计时器懒加载又读一次，等于每次首开都付一次完整解析。
- ini 在 `boot` 已读入内存（`Config` / `[Items]` / `[Notes]` 都从它解析），重复读没有收益；`theme::is_dark()` 是注册表查询，而 `look_epoch` 已维护 `system_dark` 缓存。
- 缓存失效点只有两处（写盘提交、DPI 重建），两处显式同步即可，不需要 `ArcSwap` 或共享快照——ADR-037 否决它们的理由不变。

**代价**：
- `App` 多持有一份几十字节的 `ToolState` 与两处同步点；漏同步会让 DPI 变化后重建的计时器回到旧状态，因此同步写进 `reset_panels_for_scale` 与 `step_tool_save`。
- 外部程序在 Dock 运行中直接改 ini 的 `[Tool]` 段不再被感知——旧实现也只在打开面板时读一次，行为等价。
- 组件弹窗磨砂仍是持续 GDI 抓屏 I/O 的主要来源（打开期间 50 ms 抓屏 + 25 ms 像素探针），不在本 ADR 范围；把 `PanelBg` 设为纯色即可完全关闭。

---

## ADR-091 · 磨砂四角色块：边缘归一化代替钳制，圆角纳入重建判定

**决定**：
- `frost::paint::clamp_taps` 改为 `edge_taps`：越界的高斯 tap **丢弃**，输出按实际参与权重的和归一化；`frost.wgsl` 的 `h_blur` / `v_blur` 同步实现。
- `GpuBlur::Target` 记录 `corner`（capture 图上的圆角半径），`ensure()` 把它纳入重建判定；圆角变化后强制全帧重算，避免脏列之外的旧 alpha 残留。
- `separable_blur_matches_naive_2d` 的朴素 2D 参考改用同一套边缘语义；新增 3 项 CPU 回归（左右边缘归一化、内部与全卷积一致、`compose` 四角透明且 RGB 预乘）。

**依据**：
- 旧实现把越界 tap 钳到边缘像素。**窗口左上角在水平与垂直两趟都被钳到同一个像素**，于是整个角的颜色由单个边缘像素决定；抓屏图是 25% 分辨率、显示时放大 4 倍，这个角就成了一块纯色方块。半径越大、越接近四角越明显，且栏体、菜单、设置窗口、起动台、组件弹窗共用同一条卷积内核，所以处处都有。
- 权重重归一化后，边缘像素由图像内的邻居按高斯权重平均得到，亮度与中心一致、桌面纹理延续到角落，不再有复制出来的色块。有效 tap 集合是「有效行 × 有效列」的笛卡尔积，所以「先按 x 归一化再按 y 归一化」与「2D 外积一次性归一化」等价，可分离优化仍然成立。
- 圆角 alpha 是烘焙在输出纹理里的。脏列优化只重算 `[x0-pad, x1+pad)`，若圆角半径变了而 `ensure()` 只看 `w/h/radius`，未触及的列会保留旧圆角，四角出现新旧 alpha 拼接的方块。把 `corner` 纳入重建判定即强制全帧，代价只在半径切换那一帧。
- CPU 与 WGSL 必须同时改。项目已有 4 项 `#[ignore]` 真机逐通道对照（差 ≤1），本轮实跑全过。

**代价**：
- 边缘像素的亮度不再是「边界颜色的加权重复」，而由图像内邻居决定；四角会更贴近桌面内容，但和旧截图不是逐像素一致，这是有意的视觉修正。
- WGSL 循环里多了 `wsum` 与一次除法，边缘列每像素多几条指令；边缘只占整幅图的 `2r/width`，且静止桌面本来不出帧。
- `Target` 多一个 `f32` 与一次近似比较（`abs() < 0.001`）；圆角用连续值，精确相等比较会在 DPI 或尺寸微调时反复重建，故用容差。
- 全量 `--ignored` 里 `worker::scanner_reports_running_apps` 在无可用窗口枚举的会话会超时失败，与磨砂无关；判定本修复只看 4 项 frost 对照测试。

---

## ADR-092 · 磨砂柔光用内容自适应的 W3C soft-light，强度可调

**决定**：
- 新增 `frost::glow`：从每次抓屏的 `bits` 降采样出 4×4 低频亮度场（Rec. 601），用 W3C `soft-light` 公式算出叠加色，展开成 5×5 顶点（25 顶点 / 96 索引）的 egui mesh，画在整窗 frost sheet 之后、面板 tint 之前。
- 亮度 `L` 高的区域压暗、低的区域提亮：`Cs = 0.5 + (0.5 - L) × strength`，`strength = GlowStrength / 100`，默认 50。`Cs=0.5` 是 soft-light 的中性点，所以所有调节都是围绕中性的小幅偏移。
- 方向**由内容决定**，不读取主题标志：亮主题壁纸整体偏亮 → 主要压暗；暗主题整体偏暗 → 主要提亮；两者都把背景动态范围收窄，文字对比更稳。
- 新增 `[widgets] GlowStrength`（`Key::Numeric(123)`，0..100，默认 50），设置页「组件弹窗 → 磨砂柔光」滑条；0 完全关闭。
- 柔光场在 `Spec::apply` 首次抓屏与 `poll_frost` 每个 live 帧更新；栏体（`frost_whole=false`）不叠加。

**依据（本轮检索）**：
- **W3C Compositing and Blending Level 1 §10.1.10**：`B(Cb,Cs) = Cb - (1-2Cs)·Cb·(1-Cb)`（Cs ≤ 0.5），否则 `Cb + (2Cs-1)·(D(Cb)-Cb)`，`D(Cb)` 在 `Cb ≤ 0.25` 用三次多项式、否则 `sqrt(Cb)`。它以 0.5 为分界，是以中性点为中心的非线性对比度算子——这正是「程度适中」可以由一个 0..1 标量控制的数学原因，也保证黑白极端不会变成纯黑纯白。
- **Apple HIG Materials**：常规材质「模糊并**调整背景内容的亮度**以保持文本易读」；亮背景可加约 35% 暗层；材质要「较厚更不透明以提供更好文字对比」，且效果随底层内容动态更新。我们没有改 tint 厚度，而是用柔光做同类的亮度调整。
- **Microsoft Acrylic 配方**（learn.microsoft.com/windows/apps/design/style/acrylic）：背景 → 模糊 → **排除混合层「确保放置在亚克力背景上之 UI 的对比与可读性」** → 色彩/色调叠加 → 噪声；并明确警告自定义 tint/opacity 会损害易读性。也就是说「模糊之后再加一层混合」是官方做法，不是自创装饰。
- **Bloom / 扩散调参经验**：亮度阈值取高分位找光源、柔化半径 2–8 px、用 screen/additive 回写、用 mask 控制影响范围、避免过曝。我们取 4×4 低频场而非离散热点（在 25% 抓屏图上相当于几像素尺度的柔化），并且**没有采用 screen**——screen 会漂白色彩；soft-light 保留色相与饱和度，更接近"柔光"而非"发光"。
- 工程约束：ADR-080 的实时抓屏已有 50 ms 节拍与脏列优化。若把柔光烘焙进 GPU 卷积纹理，任一局部变化都会改变全局柔光场、令脏列外的像素也必须重算，直接破坏该优化。因此柔光放在**绘制层**，与卷积解耦，代价只是每帧 25 个顶点。

**代价**：
- 柔光在面板半透明 tint（磨砂时约 78% 不透明度）之下，只有约五分之一透出，效果克制；想更明显需要拉滑条，或将来把 tint 与柔光合并成一层——后者会动到七个面板的 `paint_frame`，本轮不做。
- 25% 抓屏图的 4×4 场很粗，只表达低频明暗，不做「多个不相邻最亮/暗点」的局部热点；这样过渡更平滑、不会随桌面滚动跳动，但少了明显的光斑。
- 栏体不叠加柔光（窗口含透明悬停区与倒影边距，整窗 mesh 会画出矩形亮块）。栏体可读性继续由 `PanelStyle` 的 tint 与 overlay 承担。
- 强度是进程级 `AtomicU8`，由 `panel_style::sync_prefs` 每帧发布；设置改动在下一次出帧生效，不需要重启。真机观感（尤其浅色壁纸下）仍需实测，滑条 0..100 就是为此留的调节面。

---

## ADR-093 · 磨砂后处理加抖动，磨砂设置收敛为三个键

**决定**：
- `frost.wgsl` 的 `v_blur` 与 `illusion.wgsl` 的 `reproject` 在量化前各加
  一步确定性整数哈希抖动（±0.5/255）；CPU 参考路径 `frost::paint::apply_dither`
  用完全相同的 wrapping `u32` 运算，放在 `apply_round_alpha` 之前（预乘会把
  角落噪声归零）。
- 磨砂设置收敛：`BgMode` 是唯一材质开关（栏体、菜单、起动台、设置、组件弹窗
  全部跟随），`Blur` 是唯一模糊强度，`GlowStrength` 是唯一柔光强度。
  `frost_spec(cfg, corner_pt)` 不再接收 per-surface key；`Prefs::from_cfg` 的
  `backdrop` 与 `blur` 也只读 `BgMode` / `Blur`。
- 设置界面同步去重：`WIDGET_BLUR`、`PANEL_OPACITY`、`PANEL_OVERLAY` 原先在
  外观页与组件卡片各出现一次，现只在外观页的磨砂卡片出现；性能页不再放
  `BgMode` 开关；组件卡片只留预加载与位置。
- 兼容：`UiFrost` / `LpFrost` / `MenuFrost` / `GroupFrost` / `PanelBg` 保留在
  ini 但不再读；`WidgetBlur > 0` 在启动时一次性并入 `Blur`。
- CPU/GPU 最终图像的对照容差由 1 放宽到 2，裸纹理对照仍是 1。

**依据（本轮检索）**：
- **带宽是后处理的主要成本**：4K + RGBA16F 一次读写约 33 MB，十个独立 pass 就是
  330 MB 中间纹理往返；业界做法是 uber-pass 或合并 pass。我们的磨砂已经是
  「一次抓屏 → h/v 两次 compute dispatch → 直接注册为 egui 纹理」，没有可合并的
  多余 pass，所以本轮优化点不在 pass 数，而在输出质量。
- **8-bit 量化必然产生色带**：每通道只有 256 级，低对比渐变只占其中几级，
  相邻像素被迫吸附到同一整数，形成等值线；行业标准做法是在量化前加
  **小于 1 LSB 的抖动**（Bayer 有序、IGN、blue noise 三种），幅度约 1/255。
  egui 自己的 `dithering` 只作用于最终屏幕量化，救不回纹理里已经丢掉的精度，
  所以必须在 `textureStore` 之前做。我们选整数哈希而不是 IGN：CPU 与 WGSL 的
  wrapping `u32` 运算逐位一致，浮点 IGN 在两边可能差一位，反而破坏对照测试。
- **不要在 gamma 空间做混合**：检索里有明确的「sRGB 上做 alpha lerp 会让叠加
  发灰」案例。我们的抓屏、模糊、混合确实直接作用在 sRGB 编码值上，这是既有
  近似；改成线性空间需要整条链路解码/编码并与 egui 的 sRGB 纹理路径对齐，
  风险远大于收益，本轮不动，记录为已知限制。
- **全屏 compute 与全屏三角形**：缓存命中率实测相当（compute 95% 对 2-triangle
  87%），我们没有全屏三角形 pass，无需改。
- **磨砂是一个材质，不是一堆开关**：Windows Acrylic / Apple HIG 都是「一套材质
  + 按场景选变体」，没有按 surface 各给一个布尔开关的做法；之前的四套
  per-surface 开关加 `PanelBg` 是移植期留下的碎片。
- 玻璃拟态实践里，覆盖层噪声 ≤6% 不透明度可压色带，超过 15% 就变成可见噪点，
  支持「抖动幅度小、确定性」的选择。

**代价**：
- 抖动会让 CPU/GPU 最终图像出现 ≤2 的逐像素差，对照测试容差因此放宽；这削弱了
  一点测试强度，但裸纹理层仍保持 1，回归仍能抓到真实的算法漂移。
- 旧 per-surface 键不再读：曾经只关掉「菜单磨砂」而保留栏体磨砂的配置，会变成
  全开或全关。`WidgetBlur` 的一次性合并保留了模糊值，但「哪个 surface 开磨砂」
  的选择无法保留——这正是统一的代价。
- `BgMode` 的渐变档仍保留（旧配置兼容），但它不再是独立入口；用户偏好纯平，
  实际只会用到 0 和 2。
- 柔光/模糊/材质都变成全局唯一值，不能再给「设置窗口比菜单更模糊」这类细分；
  如果将来确实需要，应按「角色」（栏体 / 瞬态面板）分组，而不是回到 per-surface
  布尔开关。

---

## ADR-094 · 移除实验性 illusion 路径，设置按意图重新分组

**决定**：
- 删除整套实验性模糊：`shaders/illusion.rs`、`illusion.wgsl`、`FrostFrame.field`、
  `poll_illusion` / `rebuild_illusion_base` / `advance_illusion` / `refresh_for_mode`、
  `frost::set_illusion` / `illusion()`、`TRUE_BLUR_STRIPES` 与 `stripe`。
  磨砂只剩高斯一条路。`[appearance] FrostIllusion` 键保留在 ini 里以兼容旧配置，
  **不再读取**。
- 删除 About 页「连点版本号 5 次」解锁隐藏「高级」卡片的逻辑：`version_clicks` /
  `advanced` 状态、点击计数与卡片一并移除，`version_row` 变成纯展示。原本藏在那里
  的 `NET_SECURE_DNS` / `NET_MIRROR_ALL` 在「更新与网络」页已有正门，功能不丢。
- 删除更新页的「Experimental」卡片。
- 设置导航按「意图」重排为四组：**Look & feel**（Appearance / Effect / Icons）、
  **Behaviour**（Position / Interaction / Extras）、**Content & library**
  （Items / Library / Add）、**System**（Performance / UpdatePolicy / UpdateNetwork）；
  一级另有 General 与 About。组内 3–4 项，不再把 6 个 tab 堆在「Dock bar」名下。

**依据**：
- 实验路径是双倍维护面：两条渲染路径、两套开关、两套测试与两条文档链。ADR-073
  记录它的动机是省 GPU，但 25% 抓屏加脏列已经把成本压得很低；`FrostIllusion`
  默认就是 0，实际使用面接近零。用户明确要求去掉实验性功能，等于替这项权衡做了
  裁决。
- 隐藏入口是彩蛋式交互，可发现性依赖口口相传；用户明确不要。它承载的网络开关
  已在 UpdateNetwork 页有同源控件，删除不损失能力。
- 旧分组把 Appearance、Position、Icons、Interaction、Extras、Effect 六项并列，
  视觉、行为、杂项混在一起，搜索与浏览都变长。按「看起来怎样 / 怎么行为 /
  装了什么 / 怎么更新」分组后，每组职责单一，一级条目从 6 项降为 5 个分组入口
  加 2 个单页。

**代价**：
- `FrostIllusion=1` 的旧配置会被静默忽略，回到完整高斯；想省 GPU 只能降低
  `Blur` 或把 `BgMode` 设为 0。这是删除功能的必然结果。
- `frost::color_field` 不再被实时路径使用，仅保留为工具与测试参考；若后续没有
  消费者，应在下一轮一并删除，避免成为空壳。
- 设置页测试需要跟随导航重排重写（已改：`Dock 栏` → `外观与质感`，搜索自动切页
  改为断言 About，性能页改为直接设 `Page::Performance`）。
- `Page` 枚举没有变，旧会话记住的页面仍可渲染；只是它在新分组里的位置不同，
  导航高亮会落在所属组上。

---

## ADR-095 · 导航选中块滑动，组名交给顶栏

**决定**：
- 删除二级导航列顶部的组名小字（`tabs()` 里那行 `small().weak()` 标签）。
- 设置窗口的顶栏品牌位在组内显示组名（`NavGroup::label()`），回到一级时恢复
  「NookSill」。Win32 窗口标题仍是「NookSill Settings」，不跟着变，避免任务栏
  标题随点击跳动。
- 导航行的绘制拆成两遍：`nav_row` 只负责 allocate 与无障碍信息，`paint_nav_row`
  只画文字与 hover；选中背景改成一个**独立的滑动块**（`NavPill`），从上一位置
  插值到新行。时长 **160 ms、ease-out cubic**，只动位置与尺寸，不动布局。
- 动画帧用 `request_repaint_after(16 ms)` 驱动；设置窗口的 `next_repaint` 已经在
  消费 `repaint_delay`，所以生产环境能连续播放，而 kittest 的无头循环可以正常
  settle（用 `request_repaint()` 会让 `Harness::run` 永远认为界面未收敛）。

**依据（检索）**：
- **WinUI NavigationView**：选中指示条 3×16、圆角 2；面板开合 200 ms
  `cubic-bezier(0, 0.35, 0.15, 1)`。
- **WinPodX 设计系统**（对齐 WinUI）：导航选中胶囊 **150 ms**、`OutCubic`；
  页面切换本身即时。
- **ExodeUI / 02UI 的滑动指示器**：200 ms `cubic-bezier(0.16, 1, 0.3, 1)`；
  标签切换控制在 200 ms 内；「移动标记，不移动标签」；reduced motion 直接跳。
- 通用微交互区间 150–250 ms；超过 250 ms 会被感知为迟滞。取 160 ms 落在
  WinUI 的 150 ms 与通用 200 ms 之间，配合 ease-out 起步快、收尾稳。

**代价**：
- `SettingsState` 多一个 `NavPill`（两个 `Rect` + 起始时刻）；跨组切换时块会从
  上一列的选中行垂直滑到新列，若两列行数差很大，滑动距离较明显——这是「切换
  发生了」的信号，不是错误。
- 组名只在顶栏一处，`NAV_W` 只有 193 px，超长组名会被截断；当前最长的
  「Content & library」约 130 px，仍有余量。
- 动画依赖真实 `Instant`，无头测试只能断言「起点与目标不同」，不能断言中间帧
  位置；中间帧由 `NavPill::cur` 的纯几何插值保证。
- 没有接系统的「减少动画」偏好；160 ms 的位移幅度小，暂不视为无障碍风险，若
  后续要接，只需在 `draw_pill` 里把 `running` 恒置 false。

---

## ADR-096 · Esc 改为返回、返回按钮常驻可见、设置文案不可选择

**决定**：
- `settings_win/input.rs` 删除「Esc → `close_requested`」的映射，Esc 只作为普通
  按键进入 egui。
- `sidebar::tabs()` 处理 Esc：`state.sub` 存在、没有焦点输入框（`Memory::focused()`
  为空）、没有打开的 modal 或气泡时，`go_back()` 回到进入前的页面。一级界面
  Esc 不做任何事，也不关窗；关窗仍只由关闭按钮 / `Command::Close` / Alt+F4 触发。
- 返回按钮改为常驻可见：强调色 10% 填充（hover 18%）、左侧 3 px 强调色竖条、
  `strong_text_color` 的 13.5 px 文字、右侧 `Esc` 键帽提示。返回逻辑与 Esc 共用
  `go_back()`。
- `settings_ui` 首次进入时把 `Style::interaction.selectable_labels` 与
  `multi_widget_text_select` 置 false，并用 `all_styles_mut` 同时覆盖明暗两套
  style；`TextEdit`（搜索框、热键框、条目编辑）不受影响。

**依据**：
- egui 官方讨论给出的全局关闭方式就是 `style_mut(|s| s.interaction.selectable_labels
  = false)`；`Label::selectable` 是逐项覆盖。设置窗的静态文案拖动选择只会与
  ScrollArea 抢手势、留下高亮，没有复制需求；输入框必须保留选择，所以不能一刀
  切掉所有选择能力。
- Windows 设置类应用里 Esc 的语义普遍是「返回上一级 / 关闭弹层」，关窗留给
  Alt+F4 与关闭按钮；用户明确要求把 Esc 从关窗改成返回。用户按 Esc 时的心理
  预期是「退一步」，不是「丢掉整个窗口」。
- 返回按钮原先只在 hover 时出现底色、文字用 `weak_text_color`，在 4 个 tab 的
  长列表底部很容易被忽略；常驻底色加左侧强调条把它从「普通行」提升为「操作」，
  右侧 `Esc` 提示同时承担快捷键的可发现性。
- Esc 的优先级必须让位：输入框有焦点时 egui 会先用 Esc 让出焦点，不应该同时
  触发返回；modal（编辑对话框）和气泡已有自己的 Esc 处理，不能越级返回。

**代价**：
- 习惯「Esc 关窗」的用户需要改用关闭按钮或 Alt+F4。这是用户明确要求的取舍。
- `all_styles_mut` 在首次进入时改两套 style；若将来有嵌入式子界面确实需要选择
  文案，需要单独用 `Label::selectable(true)` 覆盖。
- 返回按钮常驻底色会让侧栏底部视觉重量增加；3 px 竖条在极窄窗口仍可见，但
  文字可能先被截断。
- 一级界面的 Esc 是空操作，没有「关闭窗口」的键盘路径（Alt+F4 仍在系统层）。
- 气泡（tip）的 Esc 关闭尚未实现；当前 Esc 在气泡打开时被条件挡住，不会误返回，
  也不会关气泡，需要再点一次。

---

## ADR-097 · 磨砂圆角改为几何裁剪，纹理保持方形

**决定**：
- 新增 `frost::round`：`outline`（四段圆弧）、`fan`（三角扇 + 羽化环）、`image`
  （按窗口分数取 UV 的圆角贴图）。`dock::chrome` 原先私有的 `rounded_outline` /
  `rounded_fan` 迁移到这里，渐变底盘与磨砂共用同一份实现。
- `FrameRenderer` 记录 `frost_corner`（来自 `Spec.corner_pt`）。整窗磨砂图与柔光
  mesh 都用同一个圆角轮廓裁剪；`corner <= 0.5` 时退回普通方图。
- 卷积不再烘焙圆角：`blur_frost` 传 `corner = 0`，`compose` 不再调用
  `apply_round_alpha`，25% 纹理保持方形全不透明。`apply_round_alpha` 与
  `put_alpha` 降为 `#[cfg(test)]`，继续作为 WGSL `coverage` 的对照基准。

**依据（检索）**：
- 低分辨率纹理上的圆角 alpha 一旦放大就会阶梯化。Unity 圆角实现对比明确区分
  「纹理拉伸（放大失真）」与「SDF（放大后仍清晰）」；CSS 圆角锯齿的讨论也把
  根因归到低分辨率下的像素化渲染与抗锯齿不足。
- SDF / 几何裁剪在屏幕空间按像素计算距离，天然分辨率无关，并用
  `fwidth` + `smoothstep` 得到 1 px 抗锯齿（Figma 级 SDF 架构文档、FURY 圆角
  组件的选型都得出同一结论）。
- 纹理 alpha 蒙版在缩放时会糊或阶梯，SDF 优于暴力超采样（LibGDX 的方法对比表：
  SDF 对可缩放边缘最佳，超采样成本高且不锐）。
- 我们的数字：`Blur` 附近 `corner_pt = 18`，25% 抓屏后半径只有约 5.6 texel，
  放大 4 倍后这条边由 5 个样本决定；几何轮廓在屏幕空间按 1 px 羽化，不受该
  分辨率约束。

**代价**：
- `Spec.corner_pt` 的语义从「纹理 alpha 半径」变成「UI 几何半径」，`blur_frost`
  忽略它；CPU 侧 `apply_round_alpha` 只剩测试用途，生产路径不再走圆角 coverage。
- 圆角正确性依赖调用方把 `Spec.corner_pt` 传给 `FrameRenderer`；`Spec::apply`
  已统一处理，绕过它直接 `set_frost` 的路径需要自己调 `set_frost_corner`。
- 柔光 mesh 必须共用轮廓，否则会重画四角（已处理）；忘掉这一条会让四角色块
  以另一种形式回来。
- WGSL `coverage` 在 `corner = 0` 时恒为 1，仍有几条多余指令，可在下一轮连同
  `apply_round_alpha` 一起删除；本轮保留是为了不破坏 CPU/GPU 逐通道对照。

---

## ADR-098 · 资源监视器改为可配置行集合，补齐网络 / 进程 / 运行时间

**决定**：
- 新增 `core::resource`：`ResKind` 六种读数、`ResOrder` 字符串的解析 / 清洗 /
  序列化，以及勾选与上下移动的纯函数；至少保留一行，空值回退内置顺序。
- `nooksill-platform::sysinfo` 增加 `NetSampler`、`process_count()`、
  `uptime_secs()`，与 CPU / 内存 / 磁盘共用一次 `sample()` 调用；workspace
  Cargo.toml 统一增加 `Win32_System_Diagnostics_ToolHelp` feature。
- `widgets::resource` 按配置顺序生成行几何，打开时按行数 `resize` 离屏目标；
  占用率三项画进度条，其它项只画数值与说明；**删除标题下的分隔线**。
- 设置页「组件弹窗 → 资源监视器」提供每行开关与上移 / 下移按钮，写回 `ResOrder`。

**依据（检索 + 本机源码）**：
- Windows `GetIfTable2` 返回 `MIB_IF_TABLE2`，每行 `InOctets` / `OutOctets` 是自
  接口启动以来的累计字节数，必须两次采样做差才得到速率；缓冲区由
  `FreeMibTable` 释放（windows 0.62.2 本地源码签名确认）。
- `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS)` + `Process32First/Next` 是枚举
  进程的官方接口，快照句柄必须关闭；`GetTickCount64` 返回开机毫秒数，单调，
  不受系统时钟调整影响。
- 累计计数器回绕、采样间隔非正时差分可能为负；按 0 处理比显示巨大读数安全。
  既有的 `Dock::refresh_sysinfo` 每秒调用一次，扩展字段不新增唤醒或定时器。
- 用户要求「均可自由设置和排序」，硬编码三行的面板无法承载；把行集合放进
  `core` 纯函数可让排序 / 可见性规则无头单测，UI 只负责写回配置。

**代价**：
- 面板高度随行数变化，打开时多一次 `FrameRenderer::resize` 与 `SetWindowPos`。
- 网络速率对所有非回环接口求和，VPN / WSL / Hyper-V 虚拟网卡也会计入；读数
  是整机收发活动，不是单网卡明细。
- 进程快照与接口表各是一次系统调用，仍在 UI 线程；当前每秒一次可接受，若
  将来提高采样频率需按 ADR-037 挪到工作线程。
- 新增一个 windows feature，链接面略增；`ResOrder` 是独立字符串键，不进
  `NUMERIC_KEYS`，需要在 `CONFIG.md` 单独登记。

---

## ADR-099 · 资源读数改由后台线程采样，CPU/GPU 用 PDH，温度读不到就留空

**决定**：
- 新增 `worker::SysSampler`：每秒在后台线程调用 `sysinfo::sample_all`，结果经
  `mpsc` 交给 UI；`Dock::sysinfo` 是唯一快照，面板只 `set_info`，不再自己采样。
  资源卡片不可见时线程暂停，保持「空闲零帧」。
- GPU 利用率用 PDH 英文计数器 `\GPU Engine(*)\Utilization Percentage`，取所有
  实例的**最大值**（最忙引擎），不求和。
- CPU 温度用 PDH `\Thermal Zone Information(*)\Temperature`，按 Kelvin / 0.1 K /
  Celsius 归一后只接受 20–110℃；读不到就是 `None`，面板不画温度。
- GPU 温度不实现。面板删除全部说明性小字，数值旁只保留温度与网络上行这类
  第二读数；计时器增加归零提示音、`Time's up` 徽标、等宽数字，秒表模式隐藏
  ±1 分钟按钮并相应缩短面板。
- 新增 workspace feature `Win32_System_Performance` 与 `Win32_System_Diagnostics_Debug`。

**依据（检索 + 本机源码）**：
- Microsoft Learn 回答明确：`GPU Engine` 实例由 OS/驱动定义（含 pid 与
  engtype），不同引擎的百分比**不是同一标度的分片，不能相加当总利用率**。
  社区与 Task Manager 口径都是按引擎看，取最忙引擎最接近「总览」语义。
- 英文计数器必须用 `PdhAddEnglishCounterW`：计数器名会随系统语言本地化，
  按显示名拼路径在中文 Windows 上直接失败。
- CPU 温度方面，WMI `MSAcpi_ThermalZoneTemperature` 在多数现代机器上返回空、
  主板温度或固定占位值，且需要管理员权限；`Win32_TemperatureProbe` 的
  `CurrentReading` 一般不被填充。真实核心温度需要内核驱动（HWiNFO /
  LibreHardwareMonitor 一类）。因此只做「能读到就显示」的尽力而为，不引入
  第三方依赖，也不显示假值。
- GPU 温度没有公开统一 API：Task Manager 的数据来自驱动私有接口，普通进程
  只能走厂商 SDK（NVML/ADL）或第三方驱动。不做。
- PDH 数组缓冲按**字节**计并包含实例名字符串；按项数分配会越界（本轮实测
  `STATUS_HEAP_CORRUPTION`），必须按返回的字节数分配并按 8 字节对齐。

**代价**：
- 采样线程常驻（暂停时每 500 ms 醒一次做原子检查），换来 UI 线程不再调
  `GetIfTable2` / Toolhelp / PDH。
- GPU 利用率是「最忙引擎」，与把所有引擎相加的第三方工具会不一致；多 GPU
  机器没有按适配器区分，读数来自所有实例的最大值。
- 温度在不少机器上永远为空；这是数据源缺失，不是 UI 缺陷，文档已写明。
- PDH 首次 `collect` 只建立基线，启动后第一秒的 GPU 读数可能为空。
- 秒表模式面板变矮会触发一次 `resize`，与待办数量变化时相同。

---

## ADR-100 · 面板窗口的所有权：租约、单次挂接与统一销毁

**决定**：
- 新增 `framework::WindowLease`：`CreateWindowExW` 成功后立即接管句柄，
  `FrameRenderer::new` 失败时由 `Drop` 销毁窗口；成功时 `defuse()` 把句柄交给
  `Pin<Box<Self>>`。六个面板的 `new` 全部改用该守卫。
- 删除 `ResMonWindow::attach_public` 与预加载 / 懒加载路径的二次挂接；
  `GWLP_USERDATA` 只在 `new` 内写入一次。
- `Drop` 统一调用 `framework::destroy_panel`：先释放抓屏，再清 `GWLP_USERDATA`，
  最后 `DestroyWindow`。

**依据**：
- 六个面板都是「先建窗口、后建渲染器」，`FrameRenderer::new` 的 `?` 路径当时没有
  任何对象持有 HWND，失败一次就泄漏一个隐藏窗口；预加载失败会重试，长时间运行
  会累积。
- `DestroyWindow` 同步派发 `WM_DESTROY` / `WM_NCDESTROY`，过程函数会通过
  `GWLP_USERDATA` 解引用 `self`；必须在销毁前把指针清零，否则访问的是半析构对象。
- `new` 内已经 `attach`，调用方再 `attach_public` 属于历史遗留：两次写入同一地址
  虽无害，但让「谁负责挂接」没有唯一答案。

**代价**：
- `Drop` 现在会释放抓屏并清理霜层；`FrameRenderer` 持有 `wgpu::Device` / `Queue`
  的 Arc 克隆，因此 `Gpu` 先于面板字段析构也安全，但这条依赖要记住。
- `destroy_panel` 要求窗口类型都有 `renderer` 字段；新增面板必须遵守。
- 后台线程仍是 detach 语义（`IconLoader` / `Scanner` / `SysSampler` 不 join），
  避免网络盘或驱动调用卡住进程退出；进程结束时由系统回收。

---

## ADR-101 · 控制中心亮度走 WMI + DDC/CI，按 50 ms 节流

**决定**：
- 新增 `platform::brightness`：先查 Windows WMI（`WmiMonitorBrightness` /
  `WmiMonitorBrightnessMethods`），失败再用 DDC/CI（`GetMonitorBrightness` /
  `SetMonitorBrightness`，VCP 0x10）；未选中的物理监视器句柄立刻释放，选中的
  在 `Drop` 释放。
- 控制中心的亮度行始终存在：探测成功用强调色并写硬件；失败时灰显，不伪造读数，
  拖动只重试探测（可能刚接上显示器）。面板高度恒定，不随探测结果变化。
- 拖动写入按 50 ms 节流，松手强制补写最后值；亮度值由窗口缓存，旋钮始终跟手。

**依据（检索 + 本机绑定）**：
- 外接显示器走 DDC/CI（dxva2.dll），内置笔记本屏走 Windows 自带的 WMI
  `WmiMonitorBrightness` / `WmiMonitorBrightnessMethods`；两者不通用。
  本机验证：WMI 读到 `CurrentBrightness = 100`，`WmiSetBrightness(1, 90)` 写入后
  回读为 90，恢复 100 后回读 100。
- WMI 脚本接口的 CLSID 是 `76A64158-CB41-11D1-8B02-00600806D9B6`
  （`SWbemLocator`），不是原生 `WbemLocator` 的 `4590F811-…`；用错会得到
  `E_NOINTERFACE`。方法参数必须从
  `Methods_().Item("WmiSetBrightness").InParameters().SpawnInstance_()` 生成，
  直接对实例 `SpawnInstance_` 会使写入静默失效。
- DDC/CI 是否可用取决于显示器是否开启、线缆/扩展坞是否透传；失败是常态而非
  异常，所以界面必须按能力出现。
- I2C 写入约 10–50 ms；连续拖动时每帧写会把监视器控制器打满，可能造成 OSD
  卡死或掉帧，因此必须节流。
- 显示模式切换（分辨率、HDR、独占全屏、休眠唤醒）会让 HMONITOR 与物理句柄
  失效；因此每次打开重新探测，而不是长期缓存。

**代价**：
- WMI 走 COM 自动化接口，需要 STA 初始化；每次写入包含数次 COM 调用，比 DDC
  慢（几十毫秒），因此仍然节流。
- `ExecMethod_` 在没有 out-object 时返回 `Err(HRESULT(0))`；按 HRESULT 非负判成功，
  不能只看 `Result::is_ok`。
- 每次打开重新探测会在不支持 DDC/CI 的机器上重复付一次失败开销。
- 只控制主显示器；多屏各自的亮度未分行显示。

---

## ADR-102 · 磁贴状态一律读系统，WiFi / 蓝牙可真实开关，定位与热点只读

**决定**：
- 新增 `platform::radio`：`wifi_state` / `set_wifi`（WLAN API，软件无线电）、
  `bluetooth_state` / `set_bluetooth`（WinRT `Radio`）、`location_state`（读
  `ConsentStore\location`）。
- 控制中心在每次打开时刷新状态；磁贴高亮由真实读数决定，WiFi 磁贴在已连接时
  显示 SSID。
- 点击行为：WiFi / 蓝牙切换开关；有线网络打开 `ncpa.cpl`；定位打开隐私设置；
  热点打开快速设置；设置打开系统设置。

**依据（检索 + 本机绑定）**：
- `WlanSetInterface(wlan_intf_opcode_radio_state)` 只能改软件无线电状态，硬件
  开关永远优先；状态与连接信息通过 `WlanQueryInterface` 读取。
- 蓝牙没有 Win32 电源开关；`bthprops.cpl` 的 `BluetoothEnableDiscovery` 只改
  可发现性且常需管理员。WinRT `Windows.Devices.Radios` 是官方推荐路径，
  `RequestAccessAsync` 首次会弹权限。
- 定位开关没有公开的写入 API；`ConsentStore` 只能读，直接改注册表可能被系统
  策略覆盖，因此点击仍交给设置页。
- 移动热点需要 `NetworkOperatorTetheringManager` 与连接配置文件，权限/策略
  限制多；本轮保持打开快速设置，不做半可用的开关。

**代价**：
- 蓝牙探测走 WinRT 同步等待（最长 6 s 超时），首次打开可能多等几十毫秒并弹
  权限框；被策略拒绝时磁贴保持原状态。
- WiFi / 蓝牙状态只在打开面板与切换后刷新，系统飞行模式在面板打开期间变化
  需要重新打开面板才反映。
- 定位磁贴只反映同意存储，企业策略或组策略覆盖时可能显示"开"但实际不可用。
- 热点磁贴仍无状态高亮。


---

## ADR-103 · 通用 Host Link v1 适配层：清单驱动，不认应用名

**决定**：
- `platform::hostlink` 按协议第 2 节六通道顺序发现 `mc.host-link/v1`：环境变量、
  `%APPDATA%` 主清单、exe 同目录、开始菜单、注册表指针、`.lnk`。任一通道缺失
  只跳过；首个 schema 匹配且可解析的清单胜出。
- 校验 `schema`、`app.id`、`executable.path` 与至少一个指纹；用 `app.id` 作唯一
  去重键。动作只从 `commands.*` 原样取 exe + args，点击 `activate`，健康检查
  `probe`。
- `probe` 先走 stdout，拿不到输出时读清单 `endpoints.files` 指向的
  `host-probe.json` / `host-last.json`（文件相对清单目录兜底）。
- 恢复只执行 probe 报告里的 `repair` 步骤；`EXE_CHANGED` / `LINK_STALE` /
  `EXE_MISSING` 重读清单。`ui.running: false` 视为正常。
- 探测失败保留缓存条目（未就绪/可重试），不永久移除；launchpad 发现时清单条目
  排在 `.lnk` 前，点击先问 provider，未命中才 `open_uri`。

**依据**：
- `docs/HostLink-Protocol.md` 与 `docs/Dock-Integration-Guide.md`（上游仓库与本地
  副本一致）：`.lnk` 缺失是便携部署常态；GUI 子系统不接控制台但 `Command::output()`
  管道可写 JSON；私有管道 `external_use: not-supported`，禁止连接。
- 本机实测：通道 2 命中 `%APPDATA%\modular-clipboard\host-link.json`，解析出 5 个
  命令；`--host-probe` 经 stdout 返回 `ok: true`，`ui.running: false`。
- 9 条故障注入测试（`hostlink::tests::acceptance_1..9`）全部通过。

**行为优化**：
- `repair` 已包含 `activate` 时（如 `DAEMON_NOT_RUNNING`）不再重复执行末尾的
  activate，避免闪两个窗口或重启两次 daemon。
- 文件兜底报告超过 300 秒即视为过期，不把崩溃前的旧状态当成当前健康度。
- `rescan()` 不再重复写入 `discover()` 已插入的清单。

**代价**：
- 协议固定的 bootstrap 常量（环境变量名、`Software\ModularClipboard`、开始菜单
  文件名）仍写在代码里，它们是协议的发现入口而非应用识别逻辑；除此以外没有
  应用名、版本、窗口标题、管道名或安装目录。
- 没有缓存的清单时拿不到 `commands.doctor` / `publish`，只能报 `LINK_NOT_FOUND`
  并等待重扫；这是协议允许的降级。
- launchpad 层仍按名称去重（历史行为），清单条目排在前面保证同名时不被 `.lnk`
  覆盖；`app.id` 去重只在 provider 内部生效。
- 全局 provider 用 `Mutex` 保护，UI 线程单线程访问，成本可忽略。

## ADR-104 · 磨砂边缘改用玻璃 3D 弯曲模糊包边

**决定**：
- 磨砂 sheet、栏体按件磨砂与整窗面板统一由 `frost::round::image` 绘制：在原有
  内缩实色环与边界透明 AA 环之间加入两层弯曲包边，按轮廓外法线把 UV 向外
  偏移，迎光侧保持底图、背光侧按 `RIM_DARK_GAIN` 压暗。
- 面板自身的 `PanelStyle::paint_frame` 再叠一圈内收的暗棱与亮线，使不带独立
  磨砂纹理的面板也有与整窗一致的厚玻璃观感。
- 效果参数固定在 `round.rs`（初版 `RIM_WIDTH=9pt`、`RIM_BEND=13pt`、
  `RIM_DARK_GAIN=0.32`、左上光源 `(-0.6,-0.8)`），与 ModularClipboard 的
  `glass.wgsl` 同口径；不新增配置键、不改变抓屏与卷积分辨率。
  **注意：这三个数值与「明显立体」的取向已被 ADR-121 取代**（用户后来要求
  描边轻盈），光源方向、环结构与「几何而非纹理」的做法仍然有效。

**依据**：
- 用户要求“磨砂边缘描边增加玻璃 3D 弯曲模糊效果包边”，并明确选择“明显立体”
  与“主窗口外边缘 + 内部卡片/面板描边都加”。这与 ADR-057 的纯平基调冲突，
  本 ADR 仅在磨砂轮廓带内例外；其余材质、抓屏与通道逻辑不变。
- 三层同心环直接复用已降采样、已高斯的磨砂纹理，弯曲来自 UV 位移而非新增
  pass；屏幕空间几何保证圆角与栏体按件取样都不继承 25% 抓屏分辨率的阶梯。
- 验证：`cargo test --manifest-path D:/work/MiniDock-rs/Cargo.toml -p nooksill-gpu frost::round`
  5 passed / 1 ignored；新增方向性与 UV 外弯断言守住两侧镜像。

**代价**：
- 磨砂包边出现局部方向性明暗，与 ADR-057 的“无渐变/折射/内发光”基线不同；
  影响范围严格限制在轮廓带内。
- `round::image` 每个边界点的顶点数由 `1+2n` 增至 `1+4n`；栏体与面板数量有上限，
  顶点开销可忽略。
- 包边强度没有用户滑块；要调整必须同步改 Rust 常量与 ModularClipboard 的
  WGSL/Rust 常量。


---

## ADR-104 · 扩展组件与扩展设置：设置层只读快照，宿主执行系统操作

**决定**：
- 新增一级设置页「扩展」（`Page::Extensions`）：全局开关 `HostLink` /
  `HostLinkAutoScan`、已发现应用列表与重扫 / 健康检查 / 打开三个按钮。
- `nooksill-settings` 不依赖 `platform`/`windows`：页面读
  `SettingsState::extensions`，按钮只发 `Command`。宿主在设置 tick 与打开启动台
  时同步开关，并用 `hostlink::snapshot()` / `rescan()` / `check()` /
  `activate_id()` 落地。
- 页面底部有「已支持的扩展」展示目录（当前列 ModularClipboard 与仓库地址），
  点击项目名发 `Command::OpenUrl`。该目录不参与发现与校验：provider 对任何
  `mc.host-link/v1` 清单一视同仁。
- 「添加到 Dock 栏」写入 path 为 `mc.host-link:<app.id>` 的普通 `Item`，不改
  `WidgetKind`。`Builtin::from_path` 识别前缀并画程序化剪贴板图标；左键与右键
  Open 都交给 `worker::hostlink`，因此命令仍只来自清单。
- 点击不直接调用 provider：后台线程先复制清单再在独立 provider 上执行，全局
  Mutex 不在 spawn 期间持有；`ProcessRunner` 用 `try_wait` + 2 s 上限并 kill
  超时进程。早先版本在 UI 线程同步等待 `--host-probe` stdout，首次启动或
  daemon 未就绪时会让整个 Dock 未响应。
- scheme 条目的 `Item.target` 必须是清单里的 exe：`running_key` 只读 target 或
  `.exe` 路径，scheme 本身匹配不到，会让运行扫描再生成一份临时图标，出现
  「绘制图标 + 运行图标」双份。启动时与每轮 `sync_temps` 都补写 target。
- 截图与 kittest 均覆盖新页；两个键进入 `EXTRA`（不进上游 118 键顺序），
  `CONFIG_VERSION` 升到 5。

**依据**：
- 设置层保持「无 wgpu / 无 Win32」是既有约束，测试才能在无显示器 CI 上跑；
  扩展管理不能为此引入平台依赖。
- Host Link v1 只提供 discovery / health.ping / ui.toggle；页面不展示剪贴板内容，
  也不读取私有 IPC。
- 宿主与设置窗口共享同一个 `Config` 对象，开关即时生效，写盘仍由 400 ms
  防抖统一处理。

**代价**：
- 状态多一跳（provider → SettingsState → 页面），快照不是实时流；健康检查后
  由宿主刷新快照。
- 新增一级导航项，所有遍历 `Page::ALL` 的截图 / 测试自动多一页。
- `CONFIG_VERSION` 变更要求旧 ini 走迁移路径；两个新键为 additive，缺省值即
  原先行为。

---

## ADR-105 · 内存 NFR 改为可执行三条，弃用绝对上限

**决定**：放弃「<100 MB」类绝对内存目标，改为三条可执行口径——① 无会话
增长（4 小时 soak，预热后 WS 斜率 ≤ 5 MB/h 且 R² ≤ 0.5，峰值增幅 ≤ 30 MB）；
② 增量记账（每个 feat 在 CHANGELOG 记同基准盒、同场景、预热后稳态 WS 中位数
差）；③ 软上限回归捕捉（5 分钟 quick 守护，基线 + 20 MB 告警）。口径沿用
`mem.rs` 的 PROCESS_MEMORY_COUNTERS_EX 三字段；进程级采样用 Get-Process 的
WorkingSet64 / PeakWorkingSet64 / PrivateMemorySize64 对应之。

**依据**：
- BUILD.md 实测表显示 wgpu-DX12 空设备 102–164 MB、调优后 spike 111 MB，
  绝对目标本就不可达，且随驱动/适配器/分辨率漂移。
- BUILD.md §五「方法学」记录驱动 ±15 MB 抖动，单点绝对数字无法区分噪声与回归。
- 2026-11-17 实测：release 完整 dock 进程 WS 150 MB / private 278 MB，
  同机 device 探针仅 80 MB。此前没有任何完整进程的常驻数字，也没有会话增长守护。
- 现有 `mem.rs` 只被 device 级 `probe.rs` 使用；`bin/dock` 无内存输出；性能页
  stats 实为帧耗时（`settings_win/render.rs`）；`probe-mem.sh` 是后端矩阵、单点
  采样。三者都不能回答「完整 dock 是否随会话增长」。
- 网络调研：Slint #13470 与 Ritmolux ADR-0010 遇到同类问题，后者结论一致——
  DX12 驱动栈是固定地板，把 NFR 从绝对值改成「无会话增长 + 增量记账」。

**代价**：需要一台固定基准盒与一次 4 小时 soak（self-hosted 交互桌面，GitHub
托管 runner 无桌面会话）；soak 不能进每次 gate
（gate 十几秒级，CONTRIBUTING.md:32）。quick 守护在 5 分钟尺度只做软上限与
极端斜率两判据，不承诺证明无泄漏。RDP / 虚拟机上 GPU 路径变化使绝对值失真，
故判定一律用趋势与相对差，不做跨机绝对比较。

---

## ADR-106 · 不共享 egui Context：实测收益覆盖不了 TextureId 风险

**决定**：不实施「一个 `egui::Context` + 七个 ViewportId」的省内存方案。
保留 `crates/nooksill-settings/tests/viewport_atlas.rs` 作为实测证据。

**依据**：
- egui 0.37 确实在同一 Context 的多个 viewport 间共享字体与 atlas（epaint
  `text/fonts.rs:27-43,80-88`），探针证实：七个独立 Context 付 1,835,008 字节
  atlas，单 Context 七 viewport 只付 262,144 字节。
- 但收益只有 **1.5 MB CPU**（GPU 侧最多同量）：七个面板实际停在 2048×32
  初始 atlas 档位，早先按 2048×512 估算的 12 MiB 高估约 8 倍。
- 共享 Context 而保留七个 `Renderer` 会串图：每个 `egui_wgpu::Renderer` 从
  `TextureId::User(0)` 独立编号（`renderer.rs:894-903`），frost / icon / smoke
  native texture 在共享 Context 里指向错误纹理。
- 安全形态是共享单个 Renderer，但 sample count 烧进 pipeline
  （`renderer.rs:429`），必须统一 MSAA，失去按窗口面积自适应；且十一个
  构造函数签名要改。

**代价**：放弃约 3 MB 的理论收益（占 release 完整进程 WS 150 MB 的 2%）。
换来的是保持现有纹理命名空间与逐窗口 MSAA 不变。若未来 CJK atlas 因新增
大量字形而增长到更高档位，可用探针重测后翻案。


---

## ADR-105 · 插件系统采用声明式清单，不加载第三方代码

**决定**：
- 插件包是含 `plugin.json`（`mc.dock-plugin/v1`）的目录，来自用户目录或 exe
  同目录的 `plugins/`。清单声明 `contributes.settings`（ini 键名→数字）与
  `contributes.accent`（RGB）。
- 启用 id 存 `[plugins] Enabled`；启动时与开关变更时对已启用插件按名称排序
  叠加到 `Config`，数字键走 `apply_i32` 夹紧，强调色写运行时字段。
- 首次覆盖某键前把用户值存进 `[plugins] Base`；禁用后不再被任何启用插件覆盖的
  键自动恢复该值并清掉基线。
- 设置页「扩展」新增插件列表、开关、重扫与主页按钮，显示可选的
  `plugin.description`；清单超过 64 KiB 直接跳过，列表最多每 5 秒自动重扫一次，
  手动重扫仍可立即生效。不提供代码/DLL 入口。

**依据**：
- 用户目标（主题、设置、风格）都能用数据表达；声明式包不需要 ABI 稳定性、
  沙箱或运行时，也不会把 Dock 的进程暴露给第三方代码。
- 现有 `json` 解析器与 `Config::apply_i32` 已提供校验与夹紧，边的成本最低。
- `Key::from_name` 只覆盖上游键表，插件查找补上 `EXTRA`，因此 Rust 专属键
  （如 `GlowStrength`）也能被主题引用。

**代价**：
- 插件不能实现任意逻辑，只能改变已有键；做新行为需要 Dock 本身支持。
- 插件启用期间用户手改被覆盖的键，下次应用插件时会被插件值盖掉（基线优先）；
  这是「插件管理设置」的语义，用户应先禁用再调整。
- 插件清单无签名，任何能写插件目录的人都能覆盖已启用的设置值（值仍被夹紧）。

---

## ADR-107 · 烟雾是最大可配置内存项，但默认值保留

**决定**：不改 `Smoke` 默认值（1）。记录实测：烟雾常驻约 25 MB，是三个
可配置效果里最大的一项；关闭它需用户显式设 `[effect.smoke] Smoke=0`。

**依据**：
- `scripts/mem-ab.sh`（隔离 portable 目录，release，预热后 WS 中位数）实测：
  默认 158.8 MB；`Smoke=0` 133.5 MB（−25.3）；`PreloadPanels=0` 126.8 MB
  （−32.0）；`BgMode=0` 139.2 MB（−19.6）；全关 119.8 MB（−39.0）。
- 25 MB 不是 pipeline 开销：加诊断开关跳过 `SmokeFx::with_gpu` 的两条 WGSL
  pipeline 后 WS 158.5 MB（几乎不变）。真正常驻是运行时分配：14 个 f32 流体
  场（384×128×14×4 ≈ 2.75 MB）、GPU `fields` 缓冲、输出纹理、puff 纹理与
  noise 表（192²×3×4 ≈ 0.44 MB）。
- 预加载与磨砂有重叠：`PreloadPanels=0` 后再关磨砂只多省 3.3 MB，
  因为面板磨砂本就随面板一起消失。

**代价**：保留默认视觉效果，常驻比"全关"高 39 MB。低内存场景需用户手动
关三个键，或用 `scripts/mem-ab.sh` 验证自己的配置。

**2026-11-18 更新（ADR-117 之后）**：上表是 ADR-117 **之前**的口径。隐藏窗口
现在会交回分层 DIB，`PreloadPanels=1` 也能拿回约 13.5 MiB，所以
`PreloadPanels=0` 的**剩余**收益从 32 MB 降到约 18 MB，"全关 39 MB"同比例缩水。
结论（烟雾是最大单项、默认保留）不变，但绝对数字要用同脚本重测后才可引用。

---

## ADR-108 · 线程栈与图标纹理的微优化：收益在噪声内，不做

**决定**：不改工作线程 `stack_size`、不限制 rayon 线程数、不裁剪图标纹理。
理由不是"没价值"，而是实测收益落在 ±15 MB 驱动抖动以内，改动的验证成本
高于收益。

**依据**：
- 线程栈：Windows 上 `thread::Builder::spawn` 只 reserve 虚地址，初始仅
  commit 1 页 + guard page。空闲阻塞线程的栈 WS 只有几十 KB。把 2 MB 改成
  512 KB 省的是 VA（64 位下非瓶颈），对任务管理器 WS 约等于 0。减少线程数
  才有 WS 影响，但每线程也只有 40–100 KB 量级。
- rayon：本机 `NUMBER_OF_PROCESSORS=32`，全局池默认 32 线程
  （`worker/icons.rs:39` 唯一使用点，批处理上限 `BATCH=8`）。理论上 32→4 可省约 1–3 MB。实测
  `scripts/mem-ab.sh` 三组（base / 显式 32 / 4）得 137.6 / 132.8 / 137.2 MB——
  同为 32 线程的两组差 4.8 MB，大于 32→4 的差。短采样分辨不出，收益在噪声内。
- 图标纹理：Dock 上传 256×256 RGBA8（0.25 MiB/张，源尺寸不缩放，
  `worker/icons.rs:140`）；无 mipmap（`TextureOptions::LINEAR`），去掉 mipmap
  收益为 0。bbox 裁剪与重复路径共享可省约 0.5–1.5 MB；降到 160×160 可省
  约 3 MB，但需守住 ≥126 物理 px（zoom 峰值）的视觉底线。
- 对照 ADR-107 的实测：可配置三项合计可省 39 MB，比上述所有微优化总和
  大一个数量级，且零代码风险。（该 39 MB 是 ADR-117 之前的口径，见 ADR-107
  的 2026-11-18 更新；量级对比的结论不受影响。）

**代价**：放弃合计约 2–5 MB 的理论收益。换来的是不引入栈溢出风险
（Shell/COM/WIC 线程缩栈需真机回归）、不引入图标 UV/共享的回归面。
若将来驱动抖动降低或出现专门的低内存 SKU，可用本 ADR 的数据重新评估。

---

## ADR-109 · 适配器选择：独显比核显多占 25 MB 进程 WS，但保留用户选择

**决定**：不改默认适配器策略，也不建议用户仅为省内存从独显换核显。
记录实测：在你这台双显卡机上，钉 NVIDIA 独显比核显多占约 25 MB 进程 WS。

**依据**：
- `scripts/mem-adapter.sh`（隔离 portable 目录，release，真实配置参数
  icon_size=56 / blur=14 / Msaa=4 / Smoke=0 / PreloadPanels=1，重复两轮）：
  AMD 核显 127.3 MB；默认 LowPower（也是核显）130.3–131.3 MB；
  NVIDIA 独显 154.9–155.5 MB。
- 与 device 级探针结论相反（探针里独显 87 MB < 核显 164 MB）：探针只建空
  设备，完整进程要额外算驱动 DLL 与私有堆。NVIDIA D3D12 驱动栈的私有提交
  计入进程，核显走系统共享内存部分不计入。
- MSAA 档位在独显上对进程 WS 无可见影响：4x/2x/1x 分别 155/154/164 MB
  （差异在抖动内）。**注意这是完整进程的观测，不是"MSAA 不进 WS"的证明**：
  ADR-117 的分解探针实测 GPU 目标（含 MSAA）分配时抬 WS +31 MiB，只是完整
  进程里这点差异被驱动抖动盖住了。原写"MSAA 附件走显存，不进本进程 RSS"
  是未取证的机制解释，已删。
- 首轮测到 `nvidia_msaa4` = 67 MB 是假象（驱动异步提交未稳定）；延长采样
  并重测后稳定在 155 MB。这印证 BUILD.md 方法学「比较看峰值/稳态，
  不看单次采样」。

**代价**：保留当前 `[Graphics] Adapter=NVIDIA` 配置（性能/兼容性由用户选）。
若某台机器纯为常驻内存优化且核显性能足够，改用核显可省约 25 MB——
但这是机器特定结论，不可作为全局默认。

---

## ADR-110 · 二级导航返回后高亮进入的组，不再落回常规

**决定**：`SettingsState` 增加 `primary: NavItem` 记录一级导航高亮项，与
`page` 内容页解耦；从二级返回时把 `primary` 设为打开的组，`page` 保持当前
标签，`sub = None`；删除 `return_page`。`normalize_nav` 改为仅在 `primary`
与 `page` 不一致时重新派生（外部直接设 `page` 的路径），不再把「一级高亮
组」误判成「要重开二级」。

**依据**：
- WinUI NavigationView 不自动导航也不自动恢复选中项，返回按钮只发出
  `BackRequested`；微软文档明确同一时刻只有一个导航项被选中。AI Dev
  Gallery 的实现经验指出：从子页返回后必须由应用把当前页映射回对应导航项，
  否则高亮会停在默认项（`learn.microsoft.com` 的 NavigationView 文档、
  `svrooij.io/2026/04/07/build-rail-menu-winui`）。本 bug 正是高亮固定落在
  默认的「常规」。
- 原 `go_back` 把 `page` 恢复成进入前的页（通常是 General），再由
  `nav_selected(item, page)` 推导一级高亮，结果必然是常规；而
  `normalize_nav` 在 `sub = None` 且 `page` 属于组时强制重开二级，使
  「一级高亮组但二级已关闭」这一状态无法表达。因此必须把高亮项从内容页
  中拆出来。
- 一致性检查取代「page 属于组就开二级」：外部直接设置 `page`（headless
  测试）仍派生出对应组并打开；返回时 `primary` 已拥有当前标签，不会重开。
  四个组共用同一条路径，新增组无需额外分支。

**代价**：`SettingsState` 多一个字段，`primary` 与 `page` 需保持同步——
未来直接改 `page` 的代码必须同步 `primary`，否则下一帧会被 `normalize_nav`
重派生。删除 `return_page` 后，外部读取该字段的代码需改（仓库内仅测试
断言）。返回后内容区停留在最后浏览的标签而非进入前的页，这是有意的：
让内容区与高亮的组保持一致。

---

## ADR-111 · 设置页叠加柔光与导航列的方向性揭示

**决定**：把 W3C soft-light 的纯函数与 mesh 从 `nooksill-gpu::frost::glow` 下沉到
`nooksill-settings::glow`，GPU 层 re-export 保持原路径。`SettingsState::glow` 每帧
由渲染器填入捕获场的 4×4 亮度；shell 底色、侧栏、卡片三个单层各自再叠一层
soft-light mesh（圆角用扇形网格），无桌面捕获时用固定低频场，`GlowStrength=0`
关闭。导航列切换层级时 `NavWipe` 记录方向：进入二级由上往下揭示，返回一级
由下往上揭示，220 ms；只裁剪绘制，不裁剪控件命中区。

**依据**：
- epaint 的 `Mesh`/`Vertex`/`WHITE_UV` 是 egui 官方的自定义渐变三角面绘制方式；
  `Painter::with_clip_rect` 只作用于绘制，不改变布局与命中（docs.rs `egui::Painter`）。
  因此揭示动画可以用裁剪实现，同时保持 kittest 能找到并点击每一行。
- 项目已有 `frost::glow` 的 W3C soft-light 实现与 `GlowStrength` 配置键。复用同一
  公式和强度，比在设置层另写一套混合更省，也避免两套参数解释不一致。
- 设置窗底色与侧栏/卡片都是单一半透明填充，会把底层磨砂柔光压平；在每层填充
  上按同一算子再叠一次，才能保住渐变表面的观感。
- kittest 按 `WidgetInfo` 查找节点，`Harness::run` 会跑到重绘收敛，220 ms 动画
  状态届时已清空；方向触发改在 sidebar 模块内直接测 `apply`/`go_back`，并对
  揭示裁剪写纯函数断言。
- 卡片柔光必须用卡片自身的 rect：`Frame::show` 闭包里的 `ui.clip_rect()` 是
  ScrollArea 的滚动视口，横向覆盖整个窗口，会把柔光画到侧栏下半部，形成一块
  可见的矩形。离屏截图前后对照确认改用卡片 rect 后侧栏上下均匀。

**代价**：柔光场每帧做一次 `Copy`（4×4 f32），每层多一个 21/25 顶点的 mesh，
开销可忽略；无捕获时用固定场，柔光不跟随桌面内容，但仍有层次。动画期间
命中区保持原位，视觉未揭示的 220 ms 内点到该行也会生效——这是为了让自动化
测试与键盘操作不被动画挡住，接受短暂的不一致。拆出 `pages/view.rs` 是为了让
`pages/mod.rs` 回到 600 行门禁以内。

---

## ADR-112 · Dock 自定义颜色收敛为单一纯色，设置项改用自绘控件

**决定**：自定义栏体颜色只用 `color1` 一个 COLORREF：启用后栏体是单一纯色，
`bar_colors_of` 返回同一个 RGB 两次，绘制走 `rect_filled`；`color2`、`BgColor3`、
`GradAngle`、`GradA1/A2/A3` 保留在 ini 但不再读取。`accent_tone` 开启时系统强调色
优先于自定义色。设置页把原生 checkbox + 系统颜色按钮换成项目自绘的胶囊开关 +
圆角色块，点色块展开 12 色预设板与 HEX 输入；强调色来源也从下拉改成同一套开关。

**依据**：
- ADR-057 记录了用户明确排斥渐变、折射、内发光；ADR-092 已指出用户偏好纯平、
  渐变档只剩兼容意义。本轮用户确认选「简化为单一纯色」，不是保留三色渐变。
- 检索 Windows 11 个性化颜色页：Automatic/Manual 选择 + 预设色板（选中打勾）+
  View colors 精确输入；强调色是否作用到任务栏是独立开关。映到本项目就是
  一个开关决定启不启用、一个色块决定颜色，色板负责精确取值。
- 项目已有自绘元素语言（`switch_widget`、`button`、`slider` 都用 `field_bg` /
  `hover` / accent 焦点环 + `WidgetInfo`）。用户本轮选择「项目自绘控件」，
  颜色行不应再混用 egui 原生控件。
- kittest 会检查每个控件有无可访问名；HEX 输入框必须 `labelled_by` 一个真实
  标签，否则整条测试失败。色块与预设块都用 `WidgetInfo::labeled`，名字是 HEX。

**代价**：自定义颜色不再有渐变层次；旧配置里的 `color2`/`BgColor3`/`Grad*`
被忽略，外观会变平——这是有意的。预设板只有 12 色，精确值仍靠 HEX 输入。
`SettingsState` 多两个 UI 字段（`color_edit`、`color_hex`）。原生颜色对话框
不再提供，取色范围限定在预设 + HEX。

---

## ADR-113 · 国内更新链路：网页 302 取 tag、镜像收敛、四路 Range 并发

**决定**：稳定版检查先请求 `github.com/<repo>/releases/latest`，从 `302` 的
`Location` 取 tag，再按 CI 固定命名拼出 exe 与 `.sha256` 直链；`api.github.com`
保留为 beta 通道与异常回退。内置镜像从五个收敛到实测稳定的两个
（`gh-proxy.com`、`ghfast.top`），上次验证通过的 sticky 镜像跳过测速直接用。
大文件用四路 `Range` 并发（8 MiB 分片、`Accept-Encoding: identity`、严格
`206`），任一路拿到 `200` 就丢弃分片回退单连接。新增 `UpdInterval`（小时）
与 `UpdMirror`（测速/仅镜像/仅直连）两个键，`UpdLast` 改存 Unix 小时数。

**依据**：
- 检索与实测一致：`/releases/latest` 的 `302` 走网页域名，不消耗
  `api.github.com` 的 60 次/小时共享配额；freenet 实测调用前后 `core.used`
  增量为 0。ida-hcli、ScrcpyGUI、codewf 均采用同一策略。
- 本仓库 CI 资产名由 `scripts/package.sh` 固定为
  `NookSill-<ver>-win64.exe` 与 `.sha256`，拿到 tag 即可拼 URL；摘要来自
  sidecar，校验链不变。
- 2026-11 三份国内镜像实测：`gh-proxy.com`/`ghfast.top` 全项通过且最快，
  `ghproxy.net` 大文件不稳、`gh.llkk.cc` 频繁超时，故收敛到两个。
- 跨境链路上单 TCP 连接吃不满带宽；四路 Range 并发配合分片续传是业界
  标准做法（IDM/aria2）。`206` 校验与 `identity` 编码是避免字节偏移错乱
  的必要条件（服务端忽略 Range 会回 `200`，gzip 会缩短分片）。

**代价**：302 路径拿不到 release notes 与资产大小，进度条在下载前显示
总数为 0；校验仍由 `.sha256` 保证，不影响安全性。Beta 通道继续走 API，
因为它要的是固定 `dev` 标签的预发布，网页 `latest` 不指向它。四路并发
会增加代理的连接数，设置项可选「仅直连」规避。`UpdLast` 语义从「天序号」
改为「Unix 小时」，旧值会被当成很久以前，首次升级后会多查一次——
这是可接受的迁移代价。

---

## ADR-114 · 网络代理三态与 dev 滚动发布的日期刷新

**决定**：新增 `NetProxy`（0 跟随系统 / 1 自定义 / 2 直连）与 `[update] Proxy`
字符串地址。`net::request` 在每次 `WinHttpOpen` 时按模式选择
`AUTOMATIC_PROXY` / `NAMED_PROXY` / `NO_PROXY`，配置由 `sync_prefs` 每帧发布。
CI 的 dev 发布改为「每次先删 release 与 dev tag，再基于当前 commit 重建」，
让 `published_at` 与说明里的构建时间一起刷新。

**依据**：
- WinHTTP 官方支持两种方式设置代理：`WinHttpOpen` 传入 access type 与代理名，
  或 `WinHttpSetOption(WINHTTP_OPTION_PROXY, WINHTTP_PROXY_INFO)`。前者在每次
  session 创建时生效，无需管理生命周期，契合现有「每次请求独立 session」的
  设计；自定义地址为空时退回跟随系统，避免空代理名导致 Win32 错误。
- GitHub 的 `published_at` 在 release 创建时固定，`gh release edit` 只改标题与
  说明，不会刷新 Releases 页显示的「released N ago」。滚动 tag 要显示真实
  发布时间，必须删除 release 与 tag 后重建，并在 `gh release create --target`
  指向当前 commit。
- dev tag 不以 `v` 开头，删/建它不会触发 `release` job；`on.push.tags: ["v*"]`
  只匹配正式版标签。

**代价**：删掉 dev tag 再重建会让旧 dev 链接短暂 404，且 tag 指向的 commit
每次变化——这是滚动测试通道的预期行为。三态代理是进程级全局，设置页改完
要等下一帧 `sync_prefs` 才生效（实际 < 16 ms）。自定义代理只支持地址，
不支持用户名/密码认证；需要认证的用户应在系统代理里配置后选「跟随系统」。

---

## ADR-115 · 四项收尾：去掉 Dock 自定义色，补齐起动台恢复与左侧居中

**决定**：移除 Dock 栏自定义颜色：`color_row`、外观页「Custom colours」卡片、
`bar_colors_of` 的自定义色分支与 `paint_panel` 的纯色快路径全部删除；
`color1`/`BgColor2/3`/`Grad*` 保留在 ini 但不再读。新增 `Command::AddLaunchpad`
与 `Item::launchpad()`，在「添加」页和「条目」页都能把 `nooksill:launchpad`
图标放回栏体。`Metrics::signed_widget_extra()` 让左侧条带时栏体右移半个占位
宽度，GPU 布局改用它。设置页移除 `CcEnergy`/`CcHotspot` 两个开关。

**依据**：
- 自定义颜色与 ADR-057 的纯平基调冲突，且上一轮已验证用户偏好由系统强调色
  决定栏体色调；删掉后只剩「跟随系统强调色」一条路径，状态更少。
- 起动台是 `nooksill:launchpad` 的普通 File 项，删除后没有任何入口可恢复；
  它和回收站一样属于内置项，理应和 `AddTrash` 并列提供「重新添加」。
- `base_centers` / `place_slots_insert` 无条件把栏体左移 `widget_extra/2`。
  左侧条带时占位在栏体左边，符号必须翻转，否则窗口重算后栏体仍在屏幕中心，
  与条带重叠或错位。`signed_widget_extra()` 把符号收敛到一处。
- `CcEnergy` 早已无消费者，`CcHotspot` 的实际显示由磁贴顺序决定，独立开关
  不产生可见效果；两者从设置页移除，配置键保留兼容。

**代价**：旧配置里的 `color1` 不再生效，栏体回到强调色/主题色。左侧条带的
居中位置会相对上一版右移半个条带宽度——这是修复而非回归。热点磁贴开关
消失后只能通过磁贴顺序调整，配置项仍留在 ini 不丢数据。

---

## ADR-110 · 换后端不省内存：完整进程实测 DX12 最省

**决定**：保持 DX12。评估过 Vulkan / GL 后发现它们**更吃内存**，
ADR-011 留的"内存成硬指标时可换 OpenGL 翻案"选项已被数据关闭。

**依据**：
- `scripts/mem-backend.sh`（隔离 portable、真实配置参数、重复多轮、
  预热后稳态 WS 中位数）实测：
  - AMD 核显：DX12 131–136 MB；Vulkan 183–194 MB（多 ~50 MB）
  - NVIDIA 独显：DX12 182 MB；Vulkan 200 MB；GL 246 MB
- 与 device 级探针结论相反：探针上空设备 Vulkan 比 DX12 省
  （AMD 103 vs 164、NVIDIA 79 vs 87），但完整进程要算驱动 DLL 与私有堆，
  Vulkan 驱动栈在进程内更贵。这是本项目第二次被"空设备探针 ≠ 完整进程"
  误导（第一次见 ADR-109 独显/核显）。
- `NOOKSILL_BACKEND=vulkan|gl` 是现成开关（`gpu.rs::requested_backends`），无需改代码
  即可 A/B；`ADR-072` 已实测 DX12/Vulkan 出图逐像素一致，故结果纯是内存差，
  不涉及渲染正确性。
- 换 `egui_glow`（ADR-011 原始提案）成本更高：自写 FBO 回读约 250 行 +
  RDP/VM 的 GL 1.1 回退，而 wgpu-GL 已经实测是最差的一档（246 MB）。

**代价**：放弃"换后端省内存"这条路。注意测量本身波动大（同为 DX12+NVIDIA
在两轮里 155 vs 182 MB，差 27 MB），结论靠的是**多轮趋势**而非单次绝对值；
若未来驱动大版本更新，用同一脚本重测即可。

---

## ADR-116 · 插件接口扩展到全部声明式行为

**决定**：在保持"不加载代码"的前提下扩展 `mc.dock-plugin/v1` 的 `contributes`：
新增 `text`（白名单字符串字段）、`dockItems`（临时 Dock 项）、`iconPack`
（图标覆盖）、`hotkeys`（Toggle/Launchpad 组合）；`labelColors` 增加调色板
与名称规则。数值 `settings`、`accent` 保持原样。`plugin.rs` 拆为
`plugin/{mod,parse,apply,tests}.rs`，公开路径不变。

**依据**：
- 用户要求"允许更多修改行为"，但仍要求纯声明式安全模型。所有新字段都走
  白名单、长度上限与现有 sanitizer；图标文件名拒绝路径分隔符；Dock 项以
  `temp = true` 只存在内存，禁用即移除，不污染用户 ini。
- 字符串/热键覆盖在启用时快照原值，禁用时还原；覆盖不写回 ini，因此重启后
  插件关闭即回到用户配置。数值键沿用已有 `plugin_base` 机制。
- `plugin.rs` 生产代码超过 600 行门禁阈值，按项目约定拆目录；`lib.rs` 的
  `pub mod plugin` 与全部 `pub fn` 保持不变。
- Wiki 两处维护：`docs/wiki/` 为仓库内源，GitHub Wiki 由同一批 Markdown 推送。

**代价**：新增字段都需各自的还原路径，静态 base 只在本进程有效——若插件在
应用关闭期间被禁用，重启后 ini 本来就是用户值，故无数据丢失。图标包不支持
嵌套目录，文件名需唯一。Wiki 需手动保持两处同步，没有 CI 自动镜像。

## ADR-117 · 隐藏窗口只释放分层 DIB，GPU 目标与 Context 全部保留

**决定**：`FrameRenderer` 把 `offscreen` 与 `presenter` 拆成两个独立可空槽位。
`new()` 不再分配任何像素缓冲，首帧才建；窗口隐藏时只 drop `LayeredPresenter`
（`DeleteObject` 释放 DIB），GPU 目标保留；出帧前按需重建。`render_rgba` 只
保证 offscreen，不再为没有窗口的离屏截图建 DIB。接入点为
`framework::hide_panel`、设置窗 `hide`、起动台 `close`、右键菜单与编辑窗关闭。

**依据**：
- 新增同进程 A/B 探针 `examples/mem_targets.rs`：真实分层窗口 + 真实 `render`
  上屏路径，7 个窗口（6 个预热面板 + 设置窗），ppp 1.5 / Msaa 4。NVIDIA 与
  AMD 两卡稳态完全一致：**省 13.49 MiB WS / 13.5 MiB private**，第 2 轮起逐位
  稳定，restored 与 live 漂移 **0.00**。这 7 个窗口的 DIB 解析字节合计
  13.47 MiB，与收益吻合——收益来自 DIB，与适配器无关。
  （单位口径：`MemStats` 与探针都除 1024×1024，所以本文一律写 **MiB**；
  早先版本误标成 MB，已改。）
- 先实现过"连 GPU 目标一起释放"的版本：WS 收益同样是 13.49 MiB，但**私有提交
  稳态抬高约 48 MiB**（283 → 331），6 轮确认收敛而非泄漏。只释放 DIB 后漂移
  归零，故取后者。**这 48 MiB 的归属未定位**，不要当成已知机制：同一组数据里
  restored 395.4 → 下一轮 live 331.2，光是等待就掉 64 MiB，说明采样时 wgpu 的
  延迟销毁还没追上，"永久高水位"这个说法本身也偏强。
- 新增分解探针 `examples/mem_surface.rs` 单独隔离两类缓冲。**关键是分配与
  释放并不对称**，只测一个方向会得出相反结论（GPU 目标解析总量 81.17 MiB）：
  | 方向 | NVIDIA WS | NVIDIA private | AMD WS | AMD private |
  |---|---|---|---|---|
  | 分配 GPU 目标 | **+31.36** | +143.11 | **+16.92** | +120.11 |
  | 释放（3 轮） | 0.00 | 0.00 | 0.00 | 0.00 |
  | 再分配（2 轮） | **0.00** | 0.00 | **0.00** | 0.00 |
  | 释放 DIB | **14.46** | 18.24 | **14.14** | 13.52 |
  **GPU 目标确实计入进程 WS**（分配时 +31 / +17 MiB），但**释放一点不还，
  再分配还不要钱**——内存被分配器池化留着，没交回系统。DIB 则两个方向都
  如实进出。这才是"只释放 DIB"的真正理由，不是"GPU 内存不算进 WS"。
  首轮偶有几 MiB 的释放收益是采样时机造成的：多等一个采样周期就归零。
- 这条同时**调和了 BUILD.md 结论二与本 ADR**：老 spike 测的是"分配 19 MB
  缓冲 → WS +64 MB"（获取方向），本 ADR 测的是"释放 → WS −0"（回收方向），
  两者都成立，不矛盾。老数字还是 ADR-013 调优**之前**的，不能当现值引用。
- 离屏路径不写 DIB，未触碰的 DIB 页不会常驻：用 `render_rgba` 做探针只能测出
  0.5 MB，必须走 `render` 才是真值。这条写进探针注释以免后人重踩。
- Qt 官方 `QVulkanWindowRenderer` 把 `initResources`（设备级、昂贵、保留）与
  `initSwapChainResources`（窗口尺寸级、可释放）分开，正是本改动的形状。
- DIB 是 GDI 系统内存，`DeleteObject` 立即回收，不经图形分配器。GPU 侧另有一套
  驻留记账：Microsoft Learn《Residency》说明 GPU 可访问内存在 API 对象创建时
  驻留、销毁时逐出，按显存预算管理，UMA 适配器只有一个内存段（系统内存）。
  **但"另有一套记账"不等于"进程 WS 看不见"**——上表实测分配时 WS 确实涨。
  初稿把这两件事混为一谈，是错的。
  <https://learn.microsoft.com/zh-cn/windows/win32/direct3d12/residency>
- **勘误**：本 ADR 初稿写"placed resource 归还 `gpu-allocator` 后堆不回收"，
  读源码后证伪。`gpu-allocator-0.28.0/src/d3d12/mod.rs:474-502` 的 `free` 在
  子分配器空时会 `memory_blocks[idx].take()` 并注释 "block will be destroyed on
  drop here"，**空块确实销毁**；唯一例外是保留最后一个通用块（源码注释：
  ensuring there's always at least one block/allocator readily available），
  dedicated 块空了一定释放。故不可把观测到的私有提交抬高归因于"堆不回收"。
- 缓冲落在哪类内存也读源码确认：`wgpu-hal-30.0.1/src/dx12/suballocation.rs`
  的 `create_texture` 恒为 `GpuOnly`；`create_buffer` 按 usage 分流，回读缓冲
  （仅 `MAP_READ`）是 `GpuToCpu`，且每帧被 CPU 映射读取——所以"回读页一定不
  驻留"是想当然，实测才作数（见上表）。

**代价**：重新打开窗口多一次 `CreateDIBSection`。实测（`mem_surface`，最大窗口
1340×1080，200 次）**p50 0.010–0.011 ms、p95 0.011–0.013 ms、max 0.06–0.18 ms**，
比 ADR-089 测到的建窗 + 装 CJK 字体 + 编译管线小三个数量级，预热收益不受影响。
`CreateDIBSection` 失败（GDI 资源耗尽）从构造期推迟到首帧，仍沿 `render` 的
`Result` 上抛，只是报错点后移一帧。Dock 栏本体不释放：实测其窗口 1927×233
（默认配置、12 项、dpi 144）对应 DIB **1.71 MiB**，而自动隐藏时会频繁重现，
不值得用揭示延迟换这点内存。
本改动与 `PreloadPanels=0` 互斥受益——关掉预热就没有这些窗口可释放；保留
预热则既保住首开延迟，又拿回约 13.5 MiB。

## ADR-118 · 错误类型改用 thiserror derive，按值分流的两个保留手写

**决定**：`GpuError`、`GroupError`、`ParseError`、`MutexError`、`PathsError`、
`TrayError`、`NetError` 七个类型改用 `#[derive(thiserror::Error)]`。
`LaunchError` 与 `UpdateError` **保留手写 `Display`**，前者补上
`impl std::error::Error`。`nooksill-core` 破例引入一个依赖。

**依据**：
- **零新增 crate**：`cargo tree -i thiserror` 显示 thiserror 2.0.21 早已在
  `Cargo.lock` 里，由 egui-wgpu 0.37 / wgpu 30 / naga 30 / gpu-allocator 0.28 /
  glass-backdrop 带入并参与编译。显式声明只是把既有事实写进 manifest。
- **与体积优先 profile 不冲突**：thiserror 是 proc-macro，编译期展开，没有
  运行时产物，不进二进制；`opt-level="z"` + `lto="fat"` + `strip` +
  `panic="abort"` 全部照旧。
- **体积实测（不是"零成本"想当然）**：`package.sh --release` 前后
  **8328704 → 8329216 字节，+512 字节**（+0.006%），恰好一个 PE 文件对齐单位。
  增量来自新写的 `source()` 与 `Error` impl，不是 thiserror 本身。
  after SHA256 `66ED841619CF3791CD916A8DECA1CAAB33686C4C5538c373b3c585a907b41640`。
- **运行时 i18n 不受影响**：文案走 `i18n::t` / `i18n::fmt` 查表，
  `#[error("{}", 表达式)]` 接受任意表达式，仍在 `Display` 调用时求值。
  键注册检查 `i18n/tests.rs::every_call_site_key_is_registered` 是去注释后
  **纯文本扫源码**，写在 attribute 里的键照样扫得到（门禁 core 326 项通过）。
- **两个类型无法 derive**：`LaunchError::Shell` 按 **值**分流
  （0/2/3/5 各有文案），`UpdateError::Net` 按**嵌套变体**分流
  （`Net(NetError::Status(403|429))` 单独给限流文案）。per-variant derive
  表达不了这两种分派，强行改会丢文案，故保留手写。
- **diesel 不引入**：它是 ORM + 编译期校验的查询构造器，需要 `table!` schema、
  migrations、diesel_cli 与原生 libsqlite3。本项目持久化是 INI 键值 + 手写
  JSON parser（`platform/json.rs`，连 serde 都没直接依赖），无表无 join 无查询。
  <https://docs.rs/diesel/latest/diesel/> · <https://docs.rs/thiserror/latest/thiserror/>

**代价**：
- **`nooksill-core` 的 `[dependencies]` 原本刻意为空**，注释要求"任何宿主可
  编译、任何 Win32 依赖属于越界"。thiserror 是跨平台纯 proc-macro，不违反本意，
  故把注释改述为精确口径：**只允许与宿主无关的 crate**。这是本 ADR 唯一放宽的
  架构约束，后续新增 core 依赖须照此判定。
- `PathsError::Io` 用 `#[from]` 替代手写 `From`，**副作用是新增了 `source()`**
  （原空 impl 没有）。其 `Display` 已打印 io 消息，`source()` 又返回同一个
  error，将来若引入错误链打印会重复一次。已确认当前仓库无任何链式打印
  （无 anyhow/eyre、无 `.source()` 遍历），故暂不改文案。
- **测试必须串行化语言切换**：`i18n::set_language` 是进程全局 `AtomicU8`，
  并行测试会互相改语言。`tests/error_display.rs` 用 `static LANG: Mutex<()>`
  加锁；重复加锁会死锁（std Mutex 不可重入），批量改写时踩过一次。

## ADR-119 · 双渲染路径：默认 CPU 软件光栅，GPU 加速改为可选开关

**决定**：新增「GPU 加速」设置，**默认关闭**。关闭时 Dock 栏走自研 CPU
光栅器 `nooksill_gpu::soft`，进程内**不创建 wgpu 设备**；打开时走现有
egui-wgpu 路径。**设置窗始终走 GPU**。本条推翻 ADR-001 / ADR-011 / ADR-110
的**「全进程只有一个渲染后端」这一前提**，但**不推翻它们的测量数据**——
在「必须用 GPU」的前提下，DX12 确实最省，那些数字仍然成立。

**特效策略（用户拍板）**：CPU 模式下**毛玻璃只抓一帧**、**烟雾直接关闭**。
落地方式不是新写机械——`frost::Spec::apply()` 本来就是「抓一帧 → 试 GPU →
失败回退 CPU compose」，持续刷新是独立的 `frost::Live` 线程。所以「一帧式」
= 走 compose 分支 + 不启动 Live；`frost/paint.rs::blur_rgba` 是现成的 CPU
高斯模糊。烟雾开关放在 **dock 层**而非 core：`Tuning` 定义在 nooksill-core，
core 必须与宿主无关。

**依据**：
- **奖金实测**（`examples/mem_nogpu.rs`，ppp 1.5，本机）：进程内完全不建
  GPU 设备时，空基线 WS 10.25 / 私有 1.83 MiB；加一个真实分层 Dock 窗口
  （1669×233，DIB 1.48 MiB，1028 三角形，含 CJK 字体的 egui Context 与真实
  tessellate）后 **WS 23.78 / 私有 13.84 MiB**；再加 7 个面板 WS 53.99 /
  私有 43.84 MiB。对照用户真实 GPU Dock 的 **WS 207 / 私有 381.6 MiB**。
  驱动与着色器地板是可以整块移除的，不是微优化能碰到的量级。
- **该探针只量缓冲，不量帧耗时**：光栅那一步用 memset 代替，因为扫描线
  光栅器写的是同一块分配。帧耗时由 `examples/soft_bench.rs` 单独回答，见下。
- **CPU 帧耗时实测**（`soft_bench`，ppp 1.5，12 个带纹理图标，120 帧取中位
  数，Dock 1993×233 = 0.46 Mpx）。**下面这组是坐标空间修正前的旧值，已作废**
  （当时整栏只画了 1/ppp 尺寸，覆盖像素与参与光栅的三角形都偏少）：
  静止 17.98 ms / 55.6 fps、最大放大 21.55 ms / 46.4 fps、设置窗 36.54 ms /
  27.4 fps。**修正后的真实值见下表。**
- **修正坐标空间后的帧耗时（当前有效）**：

  | 场景 | 旧值（错缩放） | 修正后 |
  |---|---|---|
  | 完整场景 静止（每图标带圆角底衬，1424 三角形） | 17.95 ms / 55.7 fps | **60.77 ms / 16.5 fps** |
  | 完整场景 最大放大（1904 三角形） | 21.51 ms / 46.5 fps | **66.45 ms / 15.0 fps** |
  | 设置窗 1340×1080 = 1.45 Mpx | 36.77 ms / 27.2 fps | **112.70 ms / 8.9 fps** |
  | SoftFrame 生产相位（无每图标底衬） | 15.65 ms / 63.9 fps | **18.84 ms / 53.1 fps** |

  常驻 WS 24.71 / 私有 15.34 MiB（基本不变，缓冲尺寸一直是对的）。
  完整场景与 SoftFrame 相位差 3.2×，是因为前者每图标多一个圆角底衬，
  三角形数差约 1400 个；**真实 Dock 画底衬，故应以完整场景的 16.5 fps 为准**。
  「设置窗走 GPU」的依据比原先更强（8.9 fps）。
- **三步优化把光栅从 43.04 ms 降到 17.72 ms（2.43×），且全部位精确**：
  ①1×1 纹理直接返回texel（egui 让所有无纹理图形走白像素，这是最热的采样）；
  ②顶点色三顶点相同时跳过四通道插值；③白色调制直接透传；
  ④**按行解析求跨度**取代逐像素包围盒测试——egui 把圆角矩形拆成中心扇形，
  每个三角形的 bbox 远大于实际覆盖区，这一项单独就把 34.92 ms 降到 18.85 ms。
  跨度只作保守裁剪（放宽 1 像素），最终仍由原精确内点测试判定，故 13 项
  像素测试逐字节不变。
- **现成 crate 不可用**：`dream-soft-render` 2.0.0 文档明确
  「every blended pixel is written with alpha 255」——**输出不透明**，
  而 Dock 是分层窗口、圆角要透出壁纸（ADR-008），不透明缓冲喂不了
  `UpdateLayeredWindow`。另有 `MAX_SURFACE_PIXELS` = 1280×720（设置窗
  1340×1080 超限）、`MAX_TEXTURE_BYTES` = 8 MiB、nearest 采样三条限制。
  `uzor-render-tiny-skia` / `truce-cpu` 都不是 egui 后端。
- **参考 wind-ui-rust**（huanfeng/wind-ui-rust）：tiny-skia + Win32/GDI DIB +
  DirectWrite，最小窗口私有内存 2.7 MiB。它证明这条路走得通，但本项目
  **已有** Win32 分层 DIB 呈现层（`present.rs`），缺的只是「把 egui 输出用
  CPU 画出来」，故不换框架、保留 egui 的控件/布局/kittest。
- **「克隆活着设备就活着」已实测**，这是空闲释放必须连面板一起丢的依据：
  建一个 `Gpu` 并 `clone()`，丢掉原始句柄后 WS 只变 **−2.23 MiB**（采样噪声
  量级），丢掉最后一个克隆才掉 **−40.83 MiB**。故隐藏面板持有的克隆足以
  撑住全部驱动分配，只把 `App.gpu` 置 `None` 是无效的。
- **坐标空间取证（曾把整条栏画错位置）**：egui 的 `ClippedPrimitive`
  **顶点位置与 `clip_rect` 都是逻辑点**，不是物理像素。两处证据：
  ①`epaint::Tessellator::tessellate_clipped_shape` 把 `clip_rect` 原样传出，
  顶点也不乘 ppp（实测 ppp=2 时 32 点的矩形顶点仍是 `0.2 / 32.2`）；
  ②`egui-wgpu` 的 `UniformBuffer.screen_size_in_points` 喂给
  `egui.wgsl` 的 `position_from_screen`，物理分辨率由 viewport
  （`size_in_pixels`）提供，裁剪则由 `ScissorRect::new` 单独乘 ppp。
  软件光栅没有 viewport，**两者都必须在 `paint` 里乘 ppp**。
  原实现两者都没乘，ppp=1 时恰好重合（16 项像素测试全过、看不出问题），
  ppp=1.5 时整条栏按 2/3 尺寸画在左上角并被裁掉——这就是 CPU 模式的
  「Dock 栏 DPI 位置问题」。已修为 `paint(prims, pixels_per_point)`
  同时缩放顶点与裁剪，回归测试 `clip_rect_is_scaled_by_pixels_per_point`
  用 ppp=2 断言远角仍被填充。
- **因此此前的 CPU 帧耗时数字偏乐观**：那些实测是在「只画了 1/ppp 尺寸」的
  栏上量的，覆盖像素数少了约 (1−1/ppp²)。修正后已重测，见下方帧耗时表。
- **像素对齐取证**：`Gpu::COLOR_FORMAT` 是 `Rgba8UnormSrgb`，egui-wgpu 0.37
  的 `fs_main_linear_framebuffer` 顺序为「gamma 空间采样 → 乘顶点色 →
  RGB 转线性（alpha 不转）→ 硬件线性混合 → 存回时编码 sRGB」。纹理是
  `Rgba8Unorm`（非 sRGB），`ColorImage` 与顶点色都是**预乘 gamma**。
  `soft::color` 严格按此顺序实现，开关切换不应改变画面。
- **实测抓到一个真 bug**：双线性在 uv=0 处若钳制**坐标**而非**每个采样点
  索引**，会把相邻透明像素按 0.5 权重混进来，使 egui 用于所有无纹理图形的
  白像素被稀释——整个 UI 掉到约 25% 不透明度（实测中心像素 [10,20,40,64]，
  应为 [40,80,160,255]）。已修为钳制索引，并固化为回归测试
  `edge_texel_is_not_diluted_by_its_neighbour`。
- **一帧式毛玻璃有个必须补的失效判定**：`capture_behind_pct` 抓的是窗口
  **当前屏幕矩形**背后的桌面。GPU 侧靠 `frost::Live` 每 tick 重读矩形，移动
  或改尺寸会自愈；CPU 侧没有线程，若不显式判定就会把旧位置的桌面切片永久
  拉伸在新位置上。故 `SoftFrame` 记录 `CaptureKey{rect,size,ppp,spec}`，
  `refresh_frost` 只在键变化时重抓，并且**必须在调用方读 `frost_backdrop()`
  之前**跑（`render.rs`）——尺寸变了会换纹理句柄，先取的句柄会指向已释放纹理。
  回归测试 `the_backdrop_is_recaptured_only_when_its_inputs_change` 用真实
  窗口逐项验证移动/改尺寸/改 DPI/改模糊半径都触发、静止与解除武装都不触发。
- **不需要为移动限流，有据**：`step_relayout` 在尺寸与原点都没变时早返回，
  `reposition()` 只有 2 个调用点；自动隐藏是**绘制期偏移**
  （`hide_cur * (bar_h + margin + 14)`，`dock/paint.rs`），窗口矩形不动。
  所以重抓只发生在换边/换屏/图标数变化/拖模糊滑杆这些离散事件上。
  实测单次抓帧+模糊（radius 14）**9.38 ms**，静止时 `refresh_frost`
  **0.0007 ms**——即静止零成本，离散事件付一次约 9 ms。
- **整窗辉光在 Dock 上本来就不存在**：`frame/render.rs` 是
  `let glow = if frost_whole { self.glow } else { None }`，而 Dock 一直
  `set_frost_whole_window(false)`（整窗 sheet 会糊掉悬停区与倒影留白）。
  故 `apply_soft` 不发布 corner/glow 没有造成任何缺失，`GlowStrength`
  影响的是面板而非 Dock 栏。抗锯齿同理不缺：egui 把羽化烘进顶点 alpha，
  MSAA 只是 GPU 侧额外的几何采样。

**代价**：
- **Dock 已接线**：`GpuAccel=0` 时 `boot.rs` **不创建 wgpu 设备**，Dock 走
  `SoftFrame`（`softframe.rs`）；`=1` 时走原 `FrameRenderer`，GPU 路径代码
  逐字未改。两者由 `bin/dock/frame_slot.rs` 的 `FrameSlot` 枚举分发，覆盖
  Dock 用到的 16 个方法。设备改为 `Option<Gpu>` + `App::gpu()` 按需创建：
  面板、菜单、Launchpad、设置窗首次打开时才付驱动地板。
- **懒创建有四个必须堵的漏**，否则开关等于没开：①`PreloadPanels=1` 会在
  启动时建齐 6 个 GPU 面板 → CPU 模式直接跳过预载；②`IconLoader::spawn`
  收 `Option<&Gpu>`，传 `None` 走无着色器路径；③`SmokeFx::with_gpu` 换成
  `SmokeFx::new()`；④`step_resmon` 每轮都跑，那里的重绘取设备必须用
  **不创建**的 `App::panel_device(&self.gpu)`（槽位存在即设备已存在）。
- **第五个漏曾使前四个白做（已修）**：`step_settings` 每轮无条件写
  `tick_settings(&self.gpu()?, ..)`。**实参先于函数体求值**，所以
  `tick_settings` 内部那句 `let Some(sw) = slot.as_mut() else { return }`
  根本挡不住设备创建——CPU 模式在第一轮 tick 就付了驱动地板。
  故本条一度写的「启动不创建设备」在修复前**是不成立的**。现改为
  `if self.settings_slot.is_some()` 才取设备，`pump_update()` 仍每轮跑。
  已把全部 **18 处 `self.gpu()`** 与 **11 处直接字段访问**逐一分类：
  每轮路径只有 step_settings / step_notes / step_group / step_resmon /
  preload，其余都在 `take_*` 标志、槽位判空或菜单命令分支之后；
  字段访问全是 `as_ref()` 或 `panel_device`，都不创建。
- **空闲释放设备（CPU 模式，5 分钟）**：`step_gpu_idle` 在
  `!gpu_accel() && gpu.is_some() && !dock_busy() && 菜单/编辑槽皆空`
  持续 300 秒后，先 `drop_panels_keeping_state()`（交接 cc_order 与计时器
  快照）再丢设置窗/Launchpad，最后 `gpu = None`。**隐藏的面板仍持有
  `Gpu` 克隆**，所以必须连面板一起丢；`Gpu` 是一束 Arc，最后一次 drop
  才真正释放驱动分配。等待取 5 分钟是为了让日常开关面板永远碰不到它，
  因为残留会随建/丢轮次爬升（见下）。
- **生产路径端到端实测**（`soft_bench` 的 SoftFrame 相位，ppp 1.5，12 图标，
  60 帧中位数）：**15.88 ms / 63.0 fps**，该相位常驻 WS 28.96 / 私有 19.35 MiB
  （含此前设置窗相位的缓冲；纯 Dock 相位为 24.78 / 15.44）。
- **CPU 路径帧率远低于此前的判断，取舍需重新拍板**：修正坐标空间后完整场景
  只有 **16.5 fps**（放大 15.0 fps），不是原先以为的 55.6 / 46.4 fps。
  用户当初「照原计划接线」是基于那组错误数字做的决定，**该决定的前提已不成立**。
  可选方向：①脏矩形局部重绘（悬停放大只影响少数图标，`present_dirty` 已存在）；
  ②静态栏缓存 + 只重画动画区；③降低每图标底衬的三角形数；④CPU 模式默认改为
  开启 GPU，只在明确要求省内存时关。尚未选定。
- **设置窗尚未强制 GPU**：目前设置窗与其他面板一样按需取设备，效果上等价
  （它必然创建设备），但「始终 GPU」这条并未写成独立断言。
- **图标圆角在 CPU 模式下并未丢失**（本条原写「CPU 版未做」，是错的）：
  `worker/icons.rs` 的 `process()` 在 shader 为 `None` 时走
  `nooksill_core::icon::apply_round_mask`，与 `icon.wgsl` 是同一套角判定
  （同样的 `r.min(bw.min(bh)/2)`、同样的 dx/dy 平方测试），两者都是硬边。
  ADR-066 早已写明「CPU 实现全部保留为回退与像素级基准」，本条曾与之矛盾。
- **打开过面板后驱动地板会留下，直到空闲释放**：CPU 模式延后了设备创建，
  并在空闲 5 分钟后归还。`gpu_drop` 探针实测（7 次采样取中位数，600 ms 沉降）：
  NVIDIA 基线 11.62 →
  建设备 129.64（**+118.02 MiB WS**）→ 丢弃设备 55.73（**+44.11 vs 基线**），
  即丢弃归还约 74 MiB，但残留 44 MiB 收不回；AMD 11.08 → 91.22（+80.14）→
  44.38（+33.30），归还约 47 MiB。**残留随建/丢轮次爬升**：NVIDIA
  44.11 → 50.18 → 51.97，AMD 33.30 → 38.16 → 45.25，说明反复建丢会渐进恶化。
  因此「最后一个面板关闭后释放设备」能省约 74 MiB，但代价是面板重开要重付
  设备创建，且每次循环留一点残留。用户拍板取**空闲若干分钟后释放**，
  已按 300 秒实现（见上）。这组残留也为 ADR-117 至今未定位的 +48 MiB
  private 提供了方向，但尚未证实是同一笔。
- **空闲释放的代价**：触发后面板重开要重建窗口与设备（一次约百毫秒量级），
  且面板内的瞬时 UI 状态（滚动位置等）丢失——持久状态已按
  `drop_panels_keeping_state` 交接。5 分钟阈值与残留爬升是同一权衡的两面。
- **两条路径长期并存**：同一份 UI 要维护两套绘制正确性，kittest 截图
  比对需要覆盖两种模式，否则 CPU 路径会悄悄劣化。
- **自研光栅器的维护成本**：抗锯齿依赖 egui 的 feathering，采样与混合
  规则必须跟着 egui 版本走；升级 egui 时要重跑像素对齐验证。

---

## ADR-120：图形设置改动后自动重启进程

**决定**：改动 `GpuAccel` 或 `[Graphics] Adapter` 后，Dock 立即退出并自动重启，
不再要求用户手动重开。实现分三段：

1. `nooksill_platform::restart::after_exit()` 写 `%TEMP%\nooksill-restart.cmd`
   并以 `cmd /C start "" /min` 脱离启动；脚本 `:wait` 轮询
   `tasklist /FI "IMAGENAME eq <exe>"`，进程消失后才 `start "" "<current>"`，
   最后 `del "%~f0"` 自删。
2. `App.gfx_key: (bool, String)` 在 `boot` 快照 `(GpuAccel, Adapter)`；
   `step_gfx_restart()` 挂在 run_loop 7.5（`step_settings` 之后），
   变化时 `touch_cfg()` + `pending_restart = true` + `PostQuitMessage(0)`。
3. `main` 关机段 `flush_pending_writes()` → `RevokeDragDrop` → `drop(app)`
   之后，若 `pending_restart` 才调 `after_exit()`。

**依据**：

- **两个设置都只在启动时生效**：`FrameSlot` 在 `boot` 按 `GpuAccel` 二选一，
  `Gpu::new(&cfg.adapter)` 也只在那里调一次。运行期改 ini 不会换渲染路径、
  也不会换卡——`satellite.rs` 原注释已写明这一点。所以「改了没反应」不是 bug，
  是设计缺口，重启是最小且确定的补法。
- **不能直接 spawn 新进程**：单实例互斥量 `SINGLETON_MUTEX` 是全局的，
  `SingleInstance::acquire()` 靠 `GetLastError() == ERROR_ALREADY_EXISTS` 判定；
  旧进程还活着时新进程会走 `boot.rs` 的 `summon(WINDOW_CLASS)` 唤起旧窗口然后退出，
  **结果是「没重启」**。因此必须等旧进程真正退出，这也是更新脚本早就采用的握手。
- **不能 `process::exit`**：`update.rs::apply_update` 的注释已记过这个坑——
  跳过析构会丢掉 AppBar 的 `ABM_REMOVE` 和配置写回。故只置标志 + `PostQuitMessage`，
  真正动作放在 `drop(app)` 之后。
- **配置一定先落盘**：`flush_pending_writes()` → `DiskWriter::shutdown(job)`
  内部 `submit(job)` 后 `thread.join()`，**会等写盘线程结束**才返回。
  新进程因此读到的是新值，不会「重启后设置回滚」。
- **不会误触发重启循环**：全仓核查 `cfg.adapter` 的写入点只有三处——
  ini 载入、插件显式 set、设置页下拉框；**显卡回退不回写 cfg**，
  所以「配置的卡找不到 → 回退核显」不会造成快照与 cfg 长期不一致。
  `gfx_key` 在 boot 用同一份 cfg 初始化，首轮必然相等。
- **脚本名与更新脚本分开**：更新用 `nooksill-update.cmd`，重启用
  `nooksill-restart.cmd`，避免互相覆盖。`main` 里两者是 `if / else if`，
  更新本身已经会重启，不重复触发。

**代价**：

- 重启会关掉所有面板与设置窗，瞬时 UI 状态（滚动位置等）丢失；持久状态靠
  退出前写盘保住。这是「设置立即生效」换来的。
- 依赖 `cmd` + `tasklist` + `ping` 三个系统命令，与更新脚本同一套依赖；
  极简 WinPE 之类缺 `tasklist` 的环境下等待循环会立刻放行，可能撞上互斥量。
  正常 Windows 桌面不受影响。
- 等待粒度是 `ping -n 2`（约 1 秒一轮），所以重启不是瞬时的，栏会消失约 1–2 秒。
- **未做真机整进程验证**：用户自己的 Dock 在跑，单实例互斥量挡住第二个实例，
  本轮没有杀用户进程。正确性由平台侧 2 项脚本断言 + 上述代码路径取证保证，
  真机重启行为待用户实际点一次开关确认。
- MSAA 仍然是「下次启动生效」，未纳入本次自动重启范围（用户只要求这两项）。

---

## ADR-121：磨砂描边减重，取向从「明显立体」改为「轻盈」

> **ADR-122 更新**：本 ADR 的参数不再是写死值，而是「轻盈」预设；出厂默认
> 已改为中间的「标准」档（6.5 / 9.5 / 0.24），比本 ADR 交付的观感略重。

**决定**：保留 ADR-104 的几何包边结构（同心环 + 外法线 UV 偏移 + 左上光源），
只把「厚度」和「明暗对比」调低。两处描边都改：

| 位置 | 参数 | 旧 | 新 |
|---|---|---|---|
| `frost/round.rs` | `RIM_WIDTH` | 9.0 pt | **4.0 pt** |
| | `RIM_BEND` | 13.0 pt | **6.0 pt** |
| | `RIM_DARK_GAIN` | 0.32 | **0.16** |
| `widgets/style.rs::paint_frame` | 暗棱宽度 | 3.0 pt | **1.5 pt** |
| | 暗棱 alpha（深/浅） | 70 / 45 | **38 / 26** |
| | 亮线 alpha（深/浅） | 72 / 90 | **50 / 64** |
| | 亮线内缩 | 3.0 pt | **1.5 pt（跟随暗棱宽度）** |

外框 `border()`（1pt，深底白 alpha 30 / 浅底黑 alpha 20）与图标底板、
tooltip 的白边（alpha 60 / 50，1pt）**都不动**——它们本来就已经很淡，
再削会让面板丢掉轮廓。

**依据**：

- 用户要求「优化磨砂玻璃描边，改得轻盈一点」。ADR-104 当时的取向是用户明确
  选的「明显立体」，本次是取向反转，故不是修 bug 而是改设计，单开 ADR。
- **重量主要来自暗侧而不是亮线**：`rim_shade` 在背光侧把纹理乘到
  `255*(1-0.32)=173`，等于给整条轮廓压了一圈灰边；降到 0.16 后是 214，
  轮廓仍在但不再像描边。面板那圈 3pt / alpha 70 的黑带同理，是「厚」的主因。
- **宽度与弯折量保持同比例**：旧 13/9 ≈ 1.44，新 6/4 = 1.5，折射观感的
  相对强度不变，只是整体变薄，避免只改宽度导致边缘出现生硬台阶。
- **亮线内缩必须跟随暗棱宽度**：原实现暗棱占 [1,4]、亮线占 [3,4]，亮线压在
  暗棱内缘。改成 `rect.shrink(band)` 后这个关系由同一个 `band` 变量维持，
  不再是两个各自写死的魔数。
- **验证（真机离屏渲染，非推断）**：`dock_shot -- ... frostsheet` 分别用新旧
  常量各渲一张 1225×247 BMP，采样 288 个点确认两张确实不同；裁栏端圆角
  3× 放大目视，旧图圆角处有一条明显更宽更深的 smear，新图收窄变淡。
  新增测试 `the_rim_stays_light` 断言背光侧 ≥200（旧值 173 会失败）、
  并从 mesh 实测环带宽度 ≤6pt（旧值 9.75 会失败），把「轻盈」钉成可回归约束。
- **`paint_frame` 的作用范围比 ADR-104 的措辞窄（实测纠正）**：全仓只有
  **calendar / control / resource / timer 四个控件**调用它；notes、group
  等面板自绘边框，不走这条路径。用 `panels_shot` 新旧各渲一轮逐像素比对：
  `panel_control` 差异 2063 点、`panel_resource` 差异 2068 点，而
  **`panel_notes_frosted` 差异 0 点**。所以本次面板侧减重只落在那四个控件上，
  ADR-104 里「面板自身的 paint_frame」这句覆盖面被高估了。
  control 面板圆角 5× 放大目视：旧图内缘亮线明显发白，新图变细变淡。

**代价**：

- 立体感弱于 ADR-104 的目标，玻璃更像薄片而非厚板；这是用户要的取向。
- 与 ModularClipboard `glass.wgsl` 的参数不再同口径，ADR-104 里那句「同口径」
  自本 ADR 起失效。
- 三个常量仍是编译期写死、没有配置键。若以后想做成「厚/薄」可调，rim 只影响
  绘制、不涉及设备创建，可以走 `sync_prefs` 热改，**不需要** ADR-120 的重启。
  （**已由 ADR-122 实现**：本表的三个值成为「轻盈」预设，默认改为「标准」。）
- 面板暗棱变淡后，浅底模式下面板与浅色壁纸的分离度下降；外框 1pt 仍在，
  但没有真机浅色壁纸下的目视确认。

## ADR-122：玻璃边缘做成三个预设档位 + 自定义档位

**决定**：把 ADR-121 写死的 rim 三参数变成可选档位，新增 4 个 `[appearance]` 键。

| 档位 | `RimStyle` | 宽度(pt) | 折射(pt) | 暗面增益 |
|---|---|---|---|---|
| 轻盈 `Rim::LIGHT` | 0 | 4.0 | 6.0 | 0.16 |
| **标准 `Rim::STANDARD`（默认）** | **1** | **6.5** | **9.5** | **0.24** |
| 厚玻璃 `Rim::THICK` | 2 | 9.0 | 13.0 | 0.32 |
| 自定义 | 3 | `RimWidth` 2–16 | `RimBend` 0–24 | `RimDark` 0–60% |

- **自定义只暴露玻璃 rim 三项**，面板暗棱与亮线不给独立键，按暗面增益自动跟随。
- **默认取中间的「标准」**，不是 ADR-121 的轻盈值，也不是 ADR-104 的厚玻璃值。
- 两个端点预设精确复现已交付过的两种观感：`LIGHT` = ADR-121，`THICK` = ADR-104。

**依据**：

- 用户要求「提供三种不同的 rim 档位和自定义 rim 档位」，并明确拍板「自定义只
  暴露玻璃 rim 三项」「默认用标准中间值」。取向选择属于用户决策，不再自行推定。
- **面板跟随用增益单轴插值**：`t = ((gain - 0.16) / (0.32 - 0.16)).clamp(0, 1)`，
  暗棱宽度 `lerp(1.5, 3.0)`、暗棱 alpha `lerp(38, 70)` / `lerp(26, 45)`、
  亮线 alpha `lerp(50, 72)` / `lerp(64, 90)`。选增益而不是宽度做轴，是因为
  ADR-121 已实测「重量主要来自暗侧」；两端点因此精确落回那两次交付的值。
- **全局存储用缩放整数原子，不用 float 原子**：宽度/折射存 tenths、增益存
  percent（`AtomicU32`，初值 65 / 95 / 24 = 标准）。Rust 没有 float 原子，
  用 `to_bits` 搬 f32 需要 const 转换且读写两端都要记住编码，缩放整数更直白。
- **自定义键改成整点是 UI 约束，不是精度取舍**：`pages/widgets/slider.rs`
  的读数直接显示原始 int + 后缀，tenths 会把 6.5pt 显示成「65」。预设仍保留
  小数，只有自定义受整数限制。
- **热改不重启**：rim 只影响绘制、不涉及设备创建，走
  `widgets::style::sync_prefs` → `frost::set_rim`，下一帧生效，
  **不走 ADR-120 的重启路径**。
- **验证（离屏渲染 + 逐像素，非推断）**：给 `dock_shot` 加第 7 个参数选档位，
  并且**经由 `widgets::style::sync_prefs(&cfg)`** 而不是直接调 `set_rim`，
  所以覆盖了「配置键 → `rim_from_cfg` → 绘制」整条真实通路。
  `frostsheet` 模式各渲一张 1225×247，逐像素比对：

  | 对比 | 差异像素 | 平均通道差 | 最大差 |
  |---|---|---|---|
  | 轻盈 vs 标准 | 9620 | 25.93 | 121 |
  | 标准 vs 厚玻璃 | 11219 | 25.06 | 123 |
  | 轻盈 vs 厚玻璃 | 13570 | 38.29 | 125 |
  | 标准 vs 自定义(7/10/24%) | 5191 | 9.42 | 97 |

  四档两两互不相同，且差异随档位跨度单调增大。栏端圆角 5× 放大目视：
  厚玻璃顶/左缘有更宽的灰带与更明显的背景位移，轻盈几乎看不出边。
- **门禁 836 项通过**（上一轮 830，新增 `rim.rs` 5 项 + `round.rs` 1 项）。
  `round.rs` 新增 `a_heavier_preset_widens_the_band`，从 mesh 实测带宽
  断言 LIGHT < STANDARD < THICK，把「档位真的有效果」钉成回归约束。
- **`the_rim_stays_light` 改为显式传 `Rim::LIGHT`**，不读全局：`rim.rs` 的
  round-trip 测试会改全局原子，若读全局会让同进程内的测试互相串扰。
- **顺带拆分 `config/keys.rs`**：加完 4 键后该文件 604 行，超过 600 行硬门禁。
  把「键 → ini 段」的映射 `section_of_numeric` 移到新的 `config/sections.rs`
  （79 行），`keys.rs` 降到 529 行。选择拆分而不是压注释，是因为键注册表每加
  一个功能就长一行，压到 600 会让下一个键立刻再次撞线。

**代价**：

- **默认观感比 ADR-121 交付时重**：标准档 6.5 / 9.5 / 0.24 介于两者之间，
  这是用户选的默认，但意味着 ADR-121 那次「减重」不再是出厂状态。
- **面板跟随只看增益，不看宽度/折射**：自定义把宽度拉到 16pt 但增益留 16%，
  玻璃 rim 会变厚而四个控件的面板边框仍是轻盈态。这是「只暴露三项」的直接
  后果，不是 bug，但两者可以不一致。
- **自定义拿不到小数**：想用 6.5pt 只能选标准预设，自定义最接近的是 6 或 7。
- **面板跟随的覆盖面仍只有四个控件**（calendar / control / resource / timer）。
  ADR-121 已实测 notes、group 自绘边框不走 `paint_frame`，本轮没有扩大范围。
- **rim 是进程级全局原子**，没有按面板/按栏体的独立覆盖能力。
- 4 个新键进入 ini 对外契约，行序即写盘序，之后不可重排。
- **没有真机整进程验证**：用户自己的 Dock 在跑，单实例互斥量挡住第二个实例，
  以上全部是离屏渲染取证；设置页新增 4 行的实际排版只有 kittest 覆盖。
- `PanelEdge` 含 f32，只能 `PartialEq` 不能 `Eq`。

## ADR-123：悬停名称标签与后缀显示做成可调配置

**决定**：新增六个 `[appearance]` 键（下标 134–139）。`LabelStripExt` 默认 1，
只改显示、不改 ini 里的条目名；`LabelFontSize` / `LabelPad` / `LabelCorner` /
`LabelMaxWidth` / `LabelOpacity` 控制气泡排版与外观。气泡改用一次 `LayoutJob`
排版，正数宽度上限交给 egui 省略号截断，并加一层柔和阴影。

**依据**：

- 用户要求「隐藏 .exe/.xxx 等后缀（默认开启）」「更多名称自定义（大小调节等）」
  「更优雅的显示」。取向属于用户决策，不自行推定。
- 检索结论：Windows 资源管理器的「隐藏已知文件类型的扩展名」只作用于文件名
  显示，且由 `HideFileExt` 控制；Dock 显示名来自 `SHGetFileInfoW(SHGFI_DISPLAYNAME)`，
  不同来源可能带或不带后缀。因此把去后缀做在显示层，而不是写回配置，避免
  改动用户数据或插件注入的名称。
- 保守的后缀判定（1–8 位 ASCII 字母数字、至少含一个字母）避免误伤版本号
  `v2.0`、点文件 `.gitignore` 与中文后缀；纯函数 `core::label::display_name` 无
  Win32 依赖，单测覆盖三类边界。
- egui 0.37 官方 `TextWrapping::truncate_at_width` 在 `max_rows = 1` 时输出省略号，
  与仓库不变式 14「量一次宽后复用 galley」一致：仍然只 shaping 一次。
- 字号等以逻辑点直接喂给 `FontId`，不再乘 `p.k`，避免 ADR-052 记过的
  「DPI 乘两遍」；气泡位置先把物理像素换算成逻辑点再与气泡尺寸混合。
- 气泡阴影是唯一新增的绘制层，只在悬停且 `labels=1` 时出现，不影响空闲零帧。

**代价**：

- 六个新键进入 ini 对外契约，行序即写盘序，之后不可重排。
- 去后缀只作用于 Dock 悬停气泡；分组面板等其它名称展示点不变。
- `LabelMaxWidth` 默认 0 保留旧的无限宽行为，长名称仍可能顶到窗口边缘被夹紧；
  想要省略号需手动设正值。
- 阴影与圆角为固定绘制层，没有独立开关；不想要的只能把不透明度调低。
- 全部改动经离屏/单测验证，未做真机整进程截图：用户 Dock 在跑，单实例互斥量
  挡住第二个实例。

## ADR-124：同应用多窗口整组判断与双模式悬停预览

**决定**：新增 `PreviewMode`（0 = Windows 同款实时缩略图，默认；1 = 窗口标题
列表）与 `PreviewDelay`（默认 400 ms），并让原有无消费者的 `Key::Preview`
成为总开关。同 exe 的多个窗口仍合并为一个 Dock 图标，但点击按整组判断：
任一成员在前台时最小化全部，否则提升最上的未最小化窗口。

**依据**：

- 用户报告「多个同一应用窗口时 Dock 判断逻辑不完全」，并要求「Windows 同款
  预览（默认），也可选列表选择」。取向由用户拍板，不自行推定。
- 检索结论：Windows 任务栏「始终合并、隐藏标签」是默认；同应用多个窗口
  合并为一个按钮，悬停显示逐窗口缩略图，点击在前台时切换到最小化。
  `DwmRegisterThumbnail` 要求目标与源都是顶层窗口，目标必须属于调用进程，
  注册与 `DwmUpdateThumbnailProperties` / `DwmUnregisterThumbnail` 都留在
  UI 线程；注册关系未调用更新前不会绘制。
- 原来的 `activate()` 只取 `EnumWindows` 的第一个 HWND；多窗口时另一个窗口
  在前台也判定为「不在前」，于是点击会把第一个窗口提到前台而不是最小化。
  整组判断把前台状态与最小化状态一次性采集，再套纯函数决策。
- 纯逻辑放进 `core::multiwindow`，Win32 只做采集与执行，避免桌面会话依赖；
  4 项单测覆盖空组、前台最小化、全最小化恢复与句柄去重。
- 预览宿主是可复用的顶层弹窗：一次 `open` 重建全部缩略图，关闭时逐个注销，
  所以窗口关闭后不会残留失效 HWND。列表模式不登记 DWM 缩略图。
- 光标停留用 `PreviewDelay` 计时，换图标即重置并关闭旧预览，避免预览跟着
  移动中的光标闪烁。

**代价**：

- 预览宿主是原生 Win32 窗口，不走 wgpu/egui 管线，样式（圆角、字体、主题）
  只有基础 GDI；与设置窗口的磨砂观感不完全一致。
- 缩略图依赖 DWM 与桌面合成；RDP / 虚拟机中可能空白，列表模式是退路。
- 每个缩略图是一次 DWM 注册，最多 12 个；预览只开一个宿主，关闭即注销，
  不会常驻。
- 新键进入 ini 对外契约；`Preview` 从死键变成有效开关，旧 ini 的值会开始
  生效（默认 1，保持旧观感）。
- 未做真机整进程验证：用户 Dock 在跑，单实例互斥量挡住第二个实例；
  纯逻辑与设置页由门禁覆盖。

## ADR-125：磨砂从「整窗一层」下沉到子元素

**决定**：面板内部的磁贴、日期格、进度轨、按钮与设置窗卡片，各自采样自己身后
那一块模糊背景，而不是继续做半透明色块。

- **图元只有一个**：`PanelStyle::paint_glass(painter, rect, radius, backdrop, hovered)`，
  取代原本**全仓无调用的死代码 `paint_card`**。材质为 Frost 且 backdrop 为 `Some`
  时铺 `frost::round::image` 再盖 `glass_tint()`；否则退回原 `card()` / `card_hover()`。
- **`frosted: bool` 参数改成 `Option<frost::Backdrop>`**，六个面板的 `draw_panel` /
  `paint_preview` 与 `render.rs` 一起改。参数不增反减，且
  `frost_backdrop().is_some()` 与 `frost_on()` 本来就等价（都是 `self.frost.is_some()`），
  所以是单一事实来源，不是新增开关。
- **覆盖范围取用户拍板的最大档**：所有小组件面板 + 启动台 + 设置窗。
- **日历只做悬停格与选中格**（用户拍板），42 格不全铺玻璃底。

| 位置 | 改成玻璃 | 保持原样 |
|---|---|---|
| 控制中心 | 关闭态磁贴 | **开启态实心 accent** |
| 日历 | Today 胶囊、翻页箭头、悬停格、选中格 | 今天实心 accent、其余 40 格 |
| 计时器 | 模式段、动作按钮、待办行 hover、输入行 | 12×12 复选框 |
| 资源监视器 | 进度轨（该面板没有卡片） | 文字行 |
| 速记 | New、悬停行、操作胶囊、翻页 | — |
| 分组 | 解散按钮、悬停 cell | 名称底板、关闭/箭头小圆 |
| 启动台 | Tab 胶囊、A–Z、＋、悬停图标底板 | 搜索框、右键菜单行 |
| 设置窗 | 全部卡片（`card()` 一处改动覆盖所有页） | 侧栏、顶栏 |

**依据**：

- **地基是现成的，不是新写的采样**：`frost::round::image()` 的 UV 就是 `p / win`
  （窗口绝对占比），源码注释明写「every piece samples the slice of the texture
  that sits behind itself」。子矩形采样属于设计内用法。
- **状态不是表面**：开启态磁贴、今天、复选框、分组名称底板保持实心。玻璃会削弱
  开关对比，把「开/关」变成「亮一点的玻璃/暗一点的玻璃」。
- **`glass_tint()` 比面板轻 60/255**：`a = panel_alpha - 60`（面板 199 → 磁贴 139），
  用户把面板拉到 100% 时磁贴跟着不透明。两条测试钉住这个关系。
- **设置窗用注入回调，不是下沉图元**：实读三个 `Cargo.toml` 确认
  `nooksill-core` 只依赖 thiserror（**没有 egui**），`nooksill-settings` 依赖
  core + egui，`nooksill-gpu` 依赖 settings。所以 settings **不能反向调**
  gpu 的 `round::image`，core 也放不了 egui 网格代码。全仓只有 **1 处 `Ctx` 构造**
  和 **2 处 `settings_ui` 调用**，加一个 `GlassHook` 参数即可，且带 rim 的实现
  仍然只有一份留在 gpu。`SettingsState` 是 `#[derive(Clone, Debug)]`，装不了闭包，
  所以走函数参数而不是 state 字段。
- **`egui::Frame` 的 fill 会盖死玻璃**：frame 背景在闭包内容之前绘制。解法是
  glass 时把 frame fill 设成 `TRANSPARENT`，在闭包里先画玻璃再补回卡片 tint，
  shadow 与 stroke 仍由 frame 画。
- **hook 交付的是「窗体自己的磨砂表面」，不是原始切片**（本轮最重要的一次修正，
  见下方实测）。
- **验证（离屏渲染 + 逐像素，非推断）**：
  - 探针升级：`panels_shot` 的 `shot()` 加 frost 开关，经 **`set_frost`**（CPU 路径
    用的同一个入口）注入合成模糊背景 + `set_frost_whole_window(true)`，
    闭包签名改成接收 `Option<Backdrop>`；新增 `calendar_win::paint_preview`，
    并把选中日移开今天，让实心今天盘与两个玻璃盘同框。
    `settings_shot` 在 `NOOKSILL_SHOT_FROST=1` 时也把同一张壁纸灌进 frost 层。
  - 断言：control / calendar / resource 的「平铺 vs 磨砂」BMP **逐字节不相等**，
    子表面若悄悄退回平铺就会失败。原有「solid == gradient 且 solid != frost」保留。
  - **设置窗卡片 tint 是实测改的，不是估的**：原 `dark_card()` 是 **215/255**，
    盖在切片上只差 **1–3 级**，等于没做玻璃。先把玻璃态降到 170/160，
    结果亮端卡片冲到 **103/255**、比窗体（86）还亮，`weak()` 行标签被洗白。
    根因是卡片采原始抓屏，动态范围比经过窗体 wash 的背景更大。
    改成 **hook 里补一层 `frost::panel_bg(dark, true)`** 后复测：

    | 采样点（893×720，深色，合成壁纸亮端→暗端） | 卡片 | 窗体间隙 |
    |---|---|---|
    | x=260 | 55 | 86 |
    | x=500 | 44 | 65 |
    | x=860 | 32 | 37 |

    卡片全程比窗体暗（恢复「深色卡片浮在磨砂窗体上」的层次），
    自身仍有 55→32 共 23 级梯度，弱色标签恢复可读。
- **开销实测（新增 `examples/glass_bench.rs`，ppp=1.5，90 帧中位数）**：

  | 单片纹理化圆角扇形 | 三角形 | 光栅 ms |
  |---|---|---|
  | radius 12（面板磁贴） | 448 | 1.22 |
  | radius 18（设置卡片） | 588 | 1.31 |

  三层隔离，把本次改动与「整窗磨砂底」分开：

  | 场景 | 平铺 | +整窗磨砂底 | +玻璃子表面 |
  |---|---|---|---|
  | 控制中心 三角形 | 4420 | 5008 | **6670（+1662）** |
  | 日历 三角形 | 3149 | 3737 | **6083（+2346）** |
  | 控制中心 细分 ms | 0.14 | 0.16 | **0.21（+0.05）** |
  | 日历 细分 ms | 0.21 | 0.27 | **0.32（+0.05）** |

- **门禁 839 项通过**（上一轮 836，新增 style 2 项 + card 1 项）。

**代价**：

- **上面的软光栅耗时不是当前 CPU 模式的开销**。核实过：`SoftFrame` / `FrameSlot`
  **只被 `bin/dock` 使用**，面板、启动台、设置窗一律走 `FrameRenderer`（GPU），
  `GpuAccel=0` 也一样。所以本轮在出厂 CPU 模式下**不增加任何软光栅成本**；
  真实增量只有 CPU 侧细分 **+0.05 ms/帧** 与 GPU 侧那 1662 / 2346 个三角形。
  作为「将来若把面板也搬到软光栅」的上界记录：控制中心 **+15.54 ms**、
  日历 **+3.54 ms**（同轮次三层对照的净差）。该假设路径下面板本来就已
  远低于 60 fps（平铺态控制中心 61.67 ms、日历 86.68 ms），
  ADR-119 遗留的 CPU 性能取舍仍未解决。
- **日历选中格的红字（节气/周末）在亮背景下对比度下降**：玻璃盘比原来的深色盘亮，
  这是「只做悬停格与选中格」的直接后果。
- **设置窗玻璃很克制**：23 级梯度 + rim 边，不是控制中心那种明显观感；
  这是为了保住密集小字的可读性主动换来的。
- **编辑对话框与右键菜单没纳入**：前者是模态弹窗、`text_field`/`button` 是无
  style/backdrop 的自由函数，接线成本高；后者用户没点名。
- **启动台搜索框与右键菜单行保持原样**，搜索框底色本来就是不透明以保证输入可读。
- **notes / group 仍自绘边框**，不走 `paint_frame`，ADR-121/122 的面板 rim 覆盖面
  没有扩大；本轮给它们加的是子元素玻璃，不是边框。
- **设置窗每帧分配一个 `Box<dyn Fn>`**（hook 不能存进 `SettingsState`）。
- **没有真机整进程验证**：用户自己的 Dock 在跑，单实例互斥量挡住第二个实例，
  以上全部是离屏渲染取证。
- **合成壁纸是刻意的高对比最坏情况**，真实桌面经 blur 后通常更平，
  所以可读性结论偏保守。

## ADR-126：重绘截止锚定在帧起点，而不是渲染完成之后

**决定**：`settings_win/render.rs` 两个分支的下一帧截止都改为
`(anchor + repaint_cap).max(Instant::now())`，`anchor` 取本帧已有的 `started`。

**依据**：

- 用户报「设置窗玻璃上下滑动时渲染抽搐」。先建 `examples/scroll_bench.rs`
  离屏 A/B：release 下磨砂 build 0.32 ms / total 8.37 ms，平铺 0.28 / 7.37，
  **两者逐帧位移序列一模一样**，玻璃只加 1.0 ms 且无尖峰 —— 抽搐不在渲染量。
- 五条假设逐一证伪：①滚动时 UV 采样口径没错，`round::image` 用 `p/win`
  采样卡片身后桌面，跟着滚动变是正确行为；②每帧重 tessellate 只 +0.04 ms；
  ③抓屏不含自身窗口，六类窗口都调了 `SetWindowDisplayAffinity`；
  ④脏列 `pad = radius.clamp(1,12)+2 = 14` 大于 `MAX_BLUR_RADIUS = 12`，够用；
  ⑤`present_bench --release 1562 1260 300`：upload p50 0.125 ms、
  present(full) p50 0.324 / p95 1.071 ms，呈现不是瓶颈。
- 真因是截止在**渲染完成之后**才计算，实际周期 = 渲染耗时 + 16 ms：
  磨砂 8.4+16 ≈ 24.0 ms（41 fps）、平铺 7.4+16 ≈ 22.3 ms（45 fps）。
  再叠上输入消息触发的即时重绘（6–10 ms 短间隔）插在长间隔之间，
  节拍成 24/24/9/24/24/9 —— 这就是抽搐。
- 修后真窗口实测（6 秒 / 外观页 / UiScale 175）：磨砂 p50 24.00 → **15.60 ms**、
  帧数 94 → **163**、p95 25.91 → 16.91、>25 ms 迟到帧 17 → **1**；
  平铺 p50 22.39 → 15.52、103 → 170 帧。磨砂与平铺差距 **1.61 → 0.08 ms**。
- 取证靠新建 `examples/settings_live.rs`：独立宿主出厂 `SettingsWindow`，
  绕开单实例互斥量，发真 `WM_MOUSEWHEEL`，并用 `FindWindowExW` +
  `GetWindowThreadProcessId` 校验 HWND 归属，避免打到用户自己开着的设置窗。

**代价**：

- 只验证了**没有 dock 争用**的简单情形；真实 dock 同时在跑时的节拍未测。
- 三个测量陷阱固化进了 `scroll_bench`，之后改测量口径要一起动：
  ①多数页在 100–150% 下放得下、无溢出滚不动，必须按用户真实 175% 测；
  ②每帧灌滚轮让 egui 缓动永不停，需要 `coast`（前 1/3 喂事件后滑行）；
  ③页头与「实时预览」静态块占采样带约 40%，会把对齐钉死在 0，
  改成按全程方差自动识别真正在动的行。
- **记录一次判断失误**：我曾把「grep 结果被 `head_limit` 截断」当成
  「全仓没有 `SetWindowDisplayAffinity`」，据此错误否证过反馈环假设。
  断言「全仓没有 X」必须不限制返回条数。

## ADR-127：磨砂实现做成三档可选，抓屏节拍开放为配置

**决定**：新增 `FrostMode`（下标 142）与七个节拍键（143–149）。三档是**阶梯**
不是三种无关外观：0 抓屏（分层 + 自抓屏 + 自模糊，全部设置有效）；
1 抓屏 + 直接透明（同样抓屏与模糊，只换呈现，blur/rim/glow 仍有效）；
2 系统背景（DWM 每帧供已模糊背景，零抓屏，blur/rim/glow 全失效）。
`Mode::captures()` / `owns_blur()` 供 UI 在模式 2 下**隐藏**失效行。

**依据**：

- 用户要求「保留原方案 + 新方案做成用户可选设置，原方案也开放更多设置项」，
  并明确接受 HostBackdrop 的代价。取向由用户拍板。
- 七个节流值原本写死在 `frost.rs` / `frost/live.rs`（CAPTURE_PCT 25、
  LIVE_ACTIVE 50 ms、LIVE_INTERVAL 100 ms、LIVE_IDLE_MAX 800 ms、
  PROBE_INTERVAL 25 ms、MIN_CAPTURE_GAP 40 ms、PROBE_FORCE_GAP 300 ms），
  全部转为 `Cadence` 的默认值，引用点逐一替换。
- 按 ADR-080，`live.rs` 循环内**每 tick 重读** cadence，滑杆改动不重启线程。
- glow 也一并隐藏：它靠抓屏采样的 `Field` 供色，模式 2 下没有采样源。
- **Blur 死档**：上游 `glass_backdrop::blur::MAX_BLUR_RADIUS = 12`，
  而 UI 推荐范围给到 14，13/14 两档没有任何效果。把 `slider_range` 的
  Blur 收到 1..12、WidgetBlur 收到 0..12，三处 `clamp(1,14)` 改用
  `clamp_radius`，并在 `boot.rs` 合并后归一，让旧 ini 里的 14 也落到 12。
  `Key::range()` 的硬边界 1..32 未动。
- 顺带查出自绘滑杆的真缺陷：accent 填充用**未钳位**的 `p=(v-lo)/(hi-lo)`，
  ini 存 blur=14 时 p=1.18，色条冲出轨道右端 18%（旋钮那边倒是钳了）。
  把钳位提到共用的 `p`。

**代价**：

- 八个新键进入 ini 对外契约，行序即写盘序，之后不可重排。
- 收窄 UI 而不是抬高上游上限：另一条路是改用户自己的 `glass-backdrop` crate
  并换 rev，**用户尚未在两者间拍板**，这里选了不动外部 crate 的一侧。
- 模式 2 下隐藏 blur/glow/rim 与整张「抓屏节拍」卡，用户 lose 掉这些调节能力；
  这是该模式的固有代价，不是实现缺陷。
- i18n 插入踩过坑：第一版脚本把「以引号开头的行」当一行数据，但 zh_cn 有
  rustfmt 折行的多行元组，新行被插进元组内部导致 E0308。改成按**括号深度**
  解析元素边界后修正；排序必须用 ordinal 比较，与 Rust 一致。

## ADR-128：非分层呈现（抓屏 + 直接透明）与逐像素命中掩码

**决定**：新增 `present/target.rs`，按 HWND 记录当前表面模式，在 present 时
按需增删 `WS_EX_LAYERED` 并切 `DWMWA_REDIRECTIONBITMAP_ALPHA`（=39）；
`present/alpha.rs` 用 `GetDC(hwnd)` + `BitBlt` + `ValidateRect` 上屏；
`present/hit.rs` 按 HWND 存 **1 bit/像素**覆盖位图，11 个窗口过程各加一行
`WM_NCHITTEST` 守卫。**不改任何一处建窗代码**。

**依据**：

- spike 实测：非分层窗口 + 该属性即可完成逐像素预乘 alpha，足以摆脱
  `WS_EX_LAYERED` + `UpdateLayeredWindow`。
- 定位职责本来就是冗余的：全部 `SetWindowPos` 调用点都各自把窗口摆到与
  render 相同的 x/y；栏体滑动动画是**在窗内画的**（`hide_offset` 进 paint），
  窗口本身不动。背景擦除也无风险：全仓 `hbrBackground` **0 命中**。
- `GetDC(hwnd)` 与 spike 当年 `BeginPaint` 的 DC **不是同一个 DC**，
  这一点不能推断，专门建 `examples/alpha_present.rs` 驱动出厂 presenter 验证：
  capture / alpha / 切回 / 再切 四变体**逐像素相同**
  （diff 70.58 / edge 4.22 / luma 109.4-45.3-250.0），resize 正常。
- **必须一起解决的回归**：非分层窗口按整矩形命中测试，连 `WM_NCHITTEST`
  都收不到，栏体悬停条、倒影留白与所有圆角会开始吞点击。掩码把 α==0 的像素
  还原成 `HTTRANSPARENT`，三点命中与分层完全一致（probe/paper/paper）。
- 掩码成本经三轮优化：逐位读改写 560×380 约 1.0 ms，改成**每 64 像素先在
  寄存器打包再写一个字**后 0.085 ms（12 倍）；1562×1260 为 0.805 ms。
  试过把打包折进 `upload_rgba_strided` 省掉重复扫描，**实测无收益**
  （0.808 vs 0.836 ms，瓶颈是内存带宽不是位置），已撤掉该折算。

**代价**：

- 每帧多约 0.8 ms（设置窗尺寸）。真窗口同条件 A/B 证明它被 16 ms 帧预算吸收：
  模式 0 p50 15.47 ms / 162 帧 / 迟到 1，模式 1 p50 **15.67** / 165 帧 / 迟到 1。
  因此**没有去改 AVX2 热路径** —— 微基准退步没有变成用户可见退步。
- 掩码不变量：upload 按当时模式决定是否打包，present 可能已切模式，
  所以 present 里按 `mask_stale || 长度不符` 重打包；`covered` 在缓冲偏短时
  **声称已覆盖**（宁可吞点击也不漏过实心像素）。`mirror_below` 写了 upload
  没见过的 alpha，末尾置 `mask_stale`。
- `present_dirty` 仍是分层专用、绕过模式切换，不能当通用入口。
- **CPU 模式（SoftFrame）与 dock reflection 路径在模式 1 下未单独实测**：
  代码上共用同一个 present，但没跑过 CPU 模式真窗口，dock 尺寸下的掩码成本未量。
- 拖拽 / hover / 输入法端到端未验，只验了 `WindowFromPoint` 三点与 resize。

## ADR-129：系统背景由 DWM 供给，compositor 进程内共享

**决定**：新增 `present/host.rs`。DispatcherQueue、`Compositor`、D3D11 设备与
`CompositionGraphicsDevice` **进程内共享一份**；每个窗口只建自己的
`DesktopWindowTarget` / 视觉树 / `CompositionDrawingSurface`。
`Spec::apply` 与 `apply_soft` 在 `!mode().captures()` 时直接返回，不抓屏。

**依据**：

- 第一轮实测暴露：首次建树 **134–174 ms**，而 presenter 在窗口隐藏时释放，
  等于每次开窗都付一次，菜单频繁开关不可接受。共享后：
  再次建树 134.641 → **0.403 ms**、切走 17.999 → **0.952 ms**、
  设置窗尺寸首次 present 143.297 → **3.656 ms**。
- 稳态（1562×1260，upload+present）：capture p50 0.653 / alpha 1.323 /
  **host 1.023 ms** —— host 比 alpha 便宜，因为它不 BitBlt。
- 画面成立且与前两模式不同：edge 4.22 → **1.60**（背景被系统模糊），
  luma spread 仍 179.0（内容在，不是平片）。来回切换全部回到各自应有值，
  证明拆树 + `DWMWA_USE_HOSTBACKDROPBRUSH` 置 false 的清理是干净的。
- 真窗口 6 秒滚动：p50 **15.45 ms** / 156 帧 / p95 16.97 / 迟到 1，
  另有一个 **177.98 ms** 尖峰即一次性初始化。
- 队列必须建在**当前线程**（`DQTYPE_THREAD_CURRENT`）：
  `CreateOnDedicatedThread` 会让 `Compositor::new()` 报 E_ACCESSDENIED。
- 内容走 D3D11 纹理拷贝而不是 `IDXGISurface1::GetDC` + GDI blit：
  GDI 写不出有意义的 alpha，会把 touched 像素全变不透明（GDI 既有限制）。
- **抓屏守卫放在真正创建 `DesktopCapture` 的两个函数里**，而不是各调用点，
  这样 `apply_backdrop` 里那次直接 `spec.apply` 也一并覆盖。
- **必须同时拆开的语义**：`frost_on()` 与六个面板原本用「手里有没有纹理」
  当作「背后有没有模糊」，模式 2 没有自家纹理会让底色从 78% 跳到 97%，
  把系统的模糊盖住。现在 `frost_on()` 表示「背后有模糊」，
  `has_frost()` 仍表示「持有纹理」，`PanelStyle::blurred()` 收口。

**代价**：

- blur / rim / glow 在该模式全部失效，模糊强度归系统，**半径不可调**。
  用户已明确接受。要可调半径需 Win2D `GaussianBlurEffect` 或手写
  `IGraphicsEffectD2D1Interop`，两者都未试。
- 一次性约 173 ms 仍在。推理上真实程序里栏体启动时先呈现，成本落在启动阶段
  而不是首次开菜单 —— **这一条是推理，未在真实 dock 上量过**。
- CPU 模式下 host.rs 仍自建 D3D11 设备，吃掉 ADR-119 的部分内存收益，
  **具体多少未测**。
- 「HostBackdrop 在 `WS_EX_LAYERED` 窗口上不生效」**仍是结构性推断**：
  没找到官方文档明说，也未测该组合。
- 全局 mode 是进程级状态，已有测试直接改它。新增依赖它的测试会互相踩，
  因此加了串行守卫并把相关测试纳入 —— 这是顺手修掉的既有竞态风险。

## ADR-130：选中态改玻璃 + 混色，语义色独立于主题色

**决定**：新增 `PanelStyle::paint_glass_accent`：磨砂切片 → 玻璃底 tint →
accent 混色（176/255）→ 1.4 px 实心 accent 描边。接入六处：控制中心已启用
磁贴、计时器模式段与开始键、日历「今天」按钮与今日格、编辑器主按钮。
另新增 `UiDanger`（150）与 `UiSuccess`（151）两个语义色键。

**依据**：

- 用户明确要求把已启用磁贴及其他选择项从实心 accent 改成「玻璃 + 混色」，
  **这推翻 ADR-125 的「保持实心」决定**。ADR-125 的理由是「状态不是表面，
  玻璃会削弱开关对比」—— 该顾虑成立，但解法不必是保持不透明。
- 实测确认了那个顾虑：混色后选中态与未选态的 RGB 距离 **54.9 → 28.9**（−47%），
  而亮度本来就几乎相同（luma 75.0 vs 75.3）—— 状态一直只靠色相区分。
  所以补一道实心 accent 描边承担状态信号，而不是把不透明度调回去。
  3× 放大后两态可分：开的有饱和边 + 白字，关的无边 + 灰字。
- 混色底下先铺玻璃 tint，给白色文字一个对比度地板，亮壁纸上也不洗白。
- 没有模糊可混时（关磨砂、抓屏失败的 RDP 回退）仍走实心 accent。
- 语义色**故意不从 accent 派生**：红必须一直意味着危险，不能跟着用户色相跑。
  默认值就是原来的颜色，所以默认外观不变。
- 盘点后纠正两处归类：编辑器 (38,39,47) 读上下文是**深色聚焦输入框底色**，
  属中性色阶，收进 `style.rs::field_focus()`，不给它加颜色键；
  分组 (46,123,246) 是通用图标 accent 槽位，硬编码等于无视用户主题色，
  直接改用 `ui.visuals().selection.bg_fill`，也不需要新键。
- 像素确认三处语义色都真的通了：速记面板 133 个新危险红像素、
  旧的 (230,110,110) **0 个**；分组 32 个运行绿；日历 400 个危险红。
- **字节序必须与全仓一致**：初版 `sem()` 按 `0xRRGGBB` 解包，而取色器存值走
  `color::to_colorref`（`0x00BBGGRR`）。运行时看着是对的，但设置里的色块显示成
  蓝色，用户一改色红蓝就互换。改为统一走 `from_colorref`，两个默认值随之改成
  4606694 / 7915600；测试改成经取色器同一路径写值，让口径漂移在门禁就暴露。

**代价**：

- 删除标签的红从 (230,110,110) 统一到 (230,74,70)，比原来略饱和。
- 混色比例 176/255 与描边宽度 1.4 px 写死，没有滑杆。
- **计时器面板没有离屏取证 example 覆盖**，那两处改动只过编译与门禁，
  没有像素验证；编辑器主按钮的混色只在模式 2 下显现。
- 两个新键进入 ini 对外契约。
- 进度条填充保持实心 accent：它编码的是数值不是选中态，不在本次改动范围。

## ADR-131：系统背景材质按调用方给的圆角矩形组裁剪

**决定**：`present::Clip` 描述一块材质轮廓（窗口物理像素 + 圆角半径）。
`LayeredPresenter::set_material_clip(&[Clip])` 每帧接收一组矩形，
`host.rs` 为每块建一个带 `CompositionGeometricClip` 的 backdrop 视觉。
空切片 = 整窗（面板/设置窗的窗口就是自身轮廓，行为不变）。
dock 由 `Dock::material_clip` 给出栏体胶囊 + 合并组件胶囊或逐卡片矩形。
同时把 `DWMWA_REDIRECTIONBITMAP_ALPHA` 从「仅模式 1」放宽到「非抓屏模式」。

**依据**：

- 缺陷量化：模式 2 下 backdrop 视觉尺寸等于整窗、无 clip 无 mask，DWM 把整个
  窗口矩形都填成系统模糊背景，完全不受内容 alpha 约束。探针按内容 alpha 分类
  像素，alpha==0 处相对基线的漂移必须为 0：panel 形状 **clear_diff 71.17 /
  越界 46892 px（占透明区 100%）**，dock 形状 **74.87 / 104360 px（100%）**。
  模式 0/1 两种形状都是 0.00 / 0。设置窗窗口≈面板所以看不出来；dock 窗口含
  倒影与留白，**48.3% 的窗口面积**变成了磨砂板。
- 逐像素遮罩这条路被系统否掉，两次都是实测：
  `CompositionMaskBrush.SetSource(backdrop_brush)` 返回
  **`hr=80070057` / "Unsupported source brush type"**；
  改成先把 backdrop 渲染进 `CompositionVisualSurface` 再遮罩，所有 API 返回 Ok
  但**更糟**——clear_diff 74.87 → **140.81**，越界仍 100%。
- 几何裁剪是被支持的路径，但单独裁剪只把越界区域的性质从「模糊板」换成
  「纯黑」：clear_diff 74.87 → **140.81**（与上一条同值）。根因是
  `target.rs::sync` 只在模式 1 开重定向 alpha，模式 2 下视觉树未覆盖处露出窗口
  自身从未绘制过的黑色重定向位图；此前 backdrop 铺满全窗把它盖住了。
  两处一起改之后：**panel / dock 两形状、模式 2 均 clear_diff 0.00 / 越界 0 px**，
  与模式 0/1 完全一致，而 bar_diff 仍是 98.32 / 93.77（栏内材质确实还在）。
- 单矩形不够：dock 的材质轮廓是栏体 + 合并组件胶囊，或栏体 + 若干独立卡片，
  是**互不相交的多块**。只裁栏体会让组件失去磨砂。多矩形正向对照：
  只给栏体时越界 0；额外给留白处一张 200×60 的卡片矩形，越界**恰好 12000 px**，
  不多不少——每层各自裁剪、互不干扰。
- 倒影**故意不给材质**：模式 0 下倒影本来就是叠在原始桌面上、没有磨砂，
  排除它才与另两模式一致。

**代价**：

- 轮廓由调用方声明，与绘制代码是两处：改了栏体/卡片的圆角或位置而忘了同步
  `material_clip`，材质就会错位。目前两者共用 `layout::map_rect`、`pxf`、
  `WIDGET_RADIUS` 与 `hide_offset`，但没有测试锁住这种一致。
- 圆角矩形之外的形状（图标放大镜、悬停气泡、烟雾）拿不到材质，
  它们本来也画在栏体之外。
- 每块矩形一个视觉 + 一个几何 + 一个 clip，多余的层塌成 0 尺寸而不销毁。
- 模式 2 现在也依赖 `REDIRECTIONBITMAP_ALPHA`（Win11 26100+）。更低的版本上
  该属性无效，未覆盖区域会退回黑底；未在该版本上实测。

## ADR-132：命中覆盖随帧刷新，并融进 upload 那一趟

**决定**：`upload_rgba_strided` 在把 RGBA 换色写进 DIB 的同一趟里产出 alpha
覆盖位（标量与 AVX2 两条路都产），`present` 不再为覆盖单独遍历整帧。
`hit::publish` 在覆盖与已发布内容相同时直接返回。
`host::upload` 复用一张常驻 staging 纹理，只在 resize 时重建。

**依据**：

- **先修的是正确性，不是性能**：`mask_stale` 过去只由 `mirror_below` 置位，
  `upload_rgba_strided` 从不置位。于是**没有倒影的窗口**——全部面板、设置窗、
  启动台、菜单、小组件，以及关掉倒影或不在下边缘的 dock——命中掩码只在第一帧
  打包一次，之后永不刷新。模式 1/2 下这些窗口的点击穿透一直用的是首帧轮廓。
- 直接改成每帧重新打包会引入一次全帧遍历，实测代价（`present_bench`，
  release，mean）：dock 1980x300 **0.242 ms**、设置窗 1562x1260 **0.798 ms**。
  这与 `hit.rs` 里既有的判断一致：那是内存带宽，不是算术。
- 融合后覆盖的增量成本落在 upload 上：dock **0.037 → 0.055 ms**（+0.018），
  设置窗 **0.127 → 0.19 ms**（+0.063）。相对独立遍历分别便宜 **13.4x / 12.7x**，
  等于把正确性修复的代价压到接近零。
- AVX2 侧每个 256-bit 向量恰好 8 像素：`and` 出 alpha 字节后 `cmpeq_epi32` +
  `movemask_ps` 一次得到 8 位覆盖，不需要逐像素读改写。
- **行尾必须冲刷累积器**：行宽不是 8 的倍数时，标量尾巴会让下一行的 8 位组
  错位，`held` 越过 64 触发移位溢出（实测 panic）。改成每行结束冲刷余位。
- 尾段不能再用「重叠存最后一个向量」的旧技巧：那会把重叠像素在覆盖里数两次。
  尾段改为标量换色 + 计位。
- `publish` 早退实测：覆盖不变时 dock **0.002 ms**、设置窗 **0.006 ms**。
  曾经怀疑位数组比对（设置窗 246 KB/帧）是剩余开销，**实测否掉了这个猜测**。
- 一致性由测试锁住：1..40 及 391、1320 各宽度下，AVX2、标量、独立 `hit::pack`
  三者产出的覆盖位逐位相同。

**代价**：

- 三模式交错调用（upload 与 present 轮流，贴近真实渲染器）的总耗时含缓存效应，
  run 间波动明显：设置窗 host 在两次运行里分别是 1.258 / 1.126 ms。
  因此结论只引用直接分项测量，不引用交错总数的差值。
- **带倒影的 dock 仍走独立打包**：`mirror_below` 在 upload 之后写 alpha，
  只能整帧重打，仍付 0.242 ms。按倒影行带重打是下一步，尚未实现。
- staging 纹理常驻，模式 2 下多占一张窗口大小的 GPU 纹理；
  换成 `UpdateSubresource` 后单项 present 未见稳定收益（dock 0.315 → 0.303 ms，
  在噪声内），保留的理由是消除每帧分配而非提速。
- 覆盖位与换色逻辑现在耦合在同一函数里，改动 SIMD 路径必须同时验证两者。


## ADR-133 抓屏失败保留旧磨砂并下一轮重试

**决定**

`Spec::apply_soft` 改为返回 `bool`，三条失败分支不再 `clear_frost()`；
`SoftFrame::refresh_frost` 只在返回真时才写 `frost_key`。

**依据**

读码发现两处耦合缺陷。其一，`frost_key` 原先在抓屏之前就写，
而 key 由窗口矩形、surface 尺寸、ppp、spec 组成；dock 窗口静止时 key 恒定，
一次瞬时抓屏失败就再也不会重试，磨砂永久消失直到窗口移动或改尺寸。
其二，失败即 `clear_frost()` 会让 `frost_backdrop()` 变 `None`，
`paint_bar` 的 `if let Some(frost) = p.frost` 整块跳过，
那一帧只剩半透明色叠在锐利桌面上——亮度会跳变。

新增测试 `a_failed_capture_keeps_the_backdrop_and_retries` 实测：
空句柄下 `apply_soft` 返回 false、已加载的 backdrop 仍在、
`frost_key` 保持未设，换回真窗口后重试落地。门禁 867 项 0 失败。

**代价**

失败时保留的是上一张背景，桌面已变则短暂偏旧；
比整块磨砂消失一帧更不易察觉，但确实是过期像素。
本条修的是「失败后的恢复」，**不是**已确认的闪烁根因：
「一瞬间变亮」的时机仍未定位，见下。

## 闪烁排查：已排除的候选（截至本次）

症状为「突然在一瞬间变亮」。以下候选均有实测或读码依据，逐条排除：

| 候选 | 判定依据 |
| --- | --- |
| 抓屏把自己抓进去（亲和性异步生效） | `affinity_race` 探针：控制组 128000/128000 命中，已排除组九档全 0，含零延迟同 tick；`DesktopCapture::new` 自身耗时 4.4 ms |
| 倒影只改 alpha 破坏预乘 | `mirror_rows` 对 `c in 0..4` 同乘 fade，预乘完好 |
| GDI 背景擦除画进重定向位图 | 全仓无 `hbrBackground`，`WM_ERASEBKGND` 返回 1 |
| `frost_wanted` 逐帧翻转丢磨砂 | 它只读 `cfg.frost_enabled()`，不随动画变化 |
| CPU 抓屏失败回退不透明底 | 会永久粘住而非闪一下（本条已按 ADR-133 修好恢复路径） |
| presenter 每帧重建 / 缺 D3D Flush | 前序探针三模式全 0 异常 |
| DispatcherQueue 饿死 | 是探针缺陷，加 pump 后 `stale=0/40` |

下一步需要「变亮发生的时机」这一信息来收敛，已问未答。

## ADR-134 柔光场按时间缓动，不再逐帧瞬跳

**决定**

`Field::ease` / `Field::ease_step` 为纯函数；`FrameRenderer::set_frost_glow`
按经过时间做指数缓动（tau = 0.18 s），首个采样整取；
`poll_frost` 改走该 setter，不再直接赋值 `self.glow`。

**依据**

柔光场是整幅抓屏的 4x4 平均亮度，按 `GlowStrength` 全强度做 W3C soft-light。
`glow_step` 探针在真实抓屏上实测（用户强度 80、深色面 cb=0.12）：

背后白块覆盖率 -> 场均值 -> 面字节（相对纯暗背景）
0% 0.1158 66；5% 0.1370 69 (+3)；15% 0.2259 77 (+11)；
30% 0.3816 89 (+23)；60% 0.7176 122 (+56)；100% 0.9804 145 (+79)。

即背后一个窗口开合，模糊图只按脏列重算，柔光却让**整面一次性跳 11..56 字节**。
这与「突然在一瞬间变亮」的症状一致。

同时排除了两条柔光内部的回退假设：150 次真实抓屏中
`capture failed=0`、`short buffer=0`、`neutral(0.5) field=0`，
场均值恒为 0.1158、最大帧间跳变 0.0000。故 `Field::sample` 的平坦 0.5 早退
与 `paint` 的 `unwrap_or_else(Field::ambient)` 在稳态下都不会命中；
`glow_field()` 本身是 latch 的，`clear_frost` 也不清它，
且 `apply_backdrop` 在 ShowWindow 之前同步抓屏，开窗首帧不会用 ambient。

缓动后按 50 ms 抓屏节拍，首帧只走 `1-exp(-0.05/0.18)=24.3%`，
+56 字节降为约 +14，约 0.5 s 收敛。三项新单测锁住：
插值不越界、两次半步与一次整步等价（与节拍无关）、单次抓屏只走部分。
门禁 870 项 0 失败。

**代价**

材质跟随桌面变慢约 0.2 s，快速切换背景时短暂偏旧。
tau 是常量未做成配置项。
**栏体不叠柔光**（ADR-092；`apply_soft` 也不发布 glow），
所以本条只作用于面板与设置窗；若闪烁发生在栏体，本条不解释它。
缓动的实际观感未在真实面板上端到端验证，仅有纯函数与抓屏侧实测。

## ADR-135 柔光场锚定窗口，修滚动时玻璃与背景错位

**决定**

新增 `mesh_rounded_anchored(rect, radius, field, strength, anchor)`：
几何仍用 `rect`，场的 `u,v` 改在 `anchor` 空间求值。
`glow::paint` 传 `ui.ctx().viewport_rect()` 作 anchor。
`mesh_rounded` 保留为 `anchor = rect` 的薄封装，供 rect 本身就是整窗的调用方。

**依据**

原 `mesh_rounded` 的 `u,v` 由元素自身 rect 归一化（`(p.x-rect.left())/rect.width()`），
于是每张卡片把整个 4x4 场压缩进自己。卡片在 ScrollArea 里上下移动时
rect 跟着动、`u,v` 不变，**柔光花纹随内容一起滑**；
而整窗磨砂纹理锚定窗口不动。同一材质的两层以不同方式移动，
表现为用户报告的「上下滑动时玻璃渲染不正常」。
ADR-111 只修了「卡片柔光误用滚动视口 clip_rect 导致画到侧栏」，
没有触及采样空间，所以那次修完仍会复现。

新增测试 `the_field_stays_put_while_content_scrolls` 同时锁住两种行为：
锚定后窗口内位置更低的卡片取到不同着色（`assert_ne`），
而元素相对形式两处着色相同（`assert_eq`）——后者正是缺陷本身。

**代价**

`paint` 现在依赖 `viewport_rect()`，离屏 harness 若未设置视口则 anchor 退化；
`field.at` 内部对 `u,v` 做 clamp，卡片部分滚出视口时边缘取到的是边界值。
观感未在真实设置窗滚动中端到端取证，仅有纯函数层证据。

## ADR-136 外观预览的壁纸光斑跟随主题色

**决定**

`preview::wallpaper` 接收 `UiAccent`；三个光斑的色相由主题色派生
（偏移 0 / 130 / 250 度），饱和度与明度沿用原值。
`UiAccent < 0` 时保留原来的蓝 / 粉 / 青常量。

**依据**

全仓扫描饱和色后确认：GPU 侧面板的写死颜色全是中性灰白，
六处 `paint_glass_accent` 已经走主题色；**唯一的写死彩色**是
`preview.rs` 的三个壁纸光斑 `(75,104,190)` / `(190,96,140)` / `(70,160,150)`，
其中蓝色是全仓唯一命中蓝色常量的位置。

只把首个光斑换成主题色、另两个派生伴生色，而不是三个都用主题色：
预览的职责是「让磨砂在多色背景上可读」，三个同色会让模糊无从体现。
沿用 `color::hue_of` / `hsv_to_rgb`（`AccentTone` 已用同一套）。
新增测试锁住首个光斑等于主题色色相、伴生色与主色相差 > 60 度、
无主题色时回退原值。

**代价**

色相偏移 130/250 与饱和明度是自选值，未做成配置项。
语义色 danger/success 仍按 ADR-130 独立于主题色，本条不动它们。

## ADR-137 重启与更新改用无控制台的脚本拉起

**决定**

去掉 `start` 这一层：`cmd /C <script>` 配 `CREATE_NO_WINDOW` 直接跑批处理，
只留一个不可见控制台，随脚本结束而消失。
抽成 `restart::spawn_hidden_script`，`restart::after_exit` 与
`update::stage::swap_script` 共用；`hidden_cmd` 为纯函数，供测试断言参数与标志。

**依据**

原两处都是 `cmd /C start "" /min <script>`。GUI 子系统探针
`examples/console_leak.rs`（`EnumWindows` 数可见 `ConsoleWindowClass`，
记录每个窗口的 PID 与标题，脚本尾部写 marker 证明文件确已执行完）实测：

| 拉法 | 运行中可见控制台 | 脚本结束后 | 脚本执行完成 |
|---|---|---|---|
| baseline | 0 | — | — |
| 新 `/C` + CREATE_NO_WINDOW | +0 | +0 | true |
| 旧 `/C start "" /min` | +1（标题 `""`） | **+1 仍在** | true |

残留窗口的 owning 进程命令行实测为
`cmd.exe /K C:\...\nooksill-probe-old.cmd`——**`start` 对批处理用 `/K` 而非 `/C`**，
脚本跑完控制台不关，这就是用户报告的「重启后打开一个空 cmd」。
两个症状同源：外层 `cmd` 从 GUI 父进程 spawn 会新建控制台，
`/min` 只作用于被 `start` 拉起的那个窗口，管不到外层。

探针必须是 GUI 子系统（`#![windows_subsystem = "windows"]`）：
控制台父进程会让 `cmd` 共享自己的控制台，症状不复现。
新增测试 `the_script_runs_without_any_console_window` 锁住
「只有 /C 与脚本路径、不含 start 与 /min、标志含 CREATE_NO_WINDOW」。

**代价**

脚本进程从孙进程（`start` 分离）变成 dock 的直接子进程。
Windows 不因父进程退出而杀子进程，探针里新拉法的脚本确实跑完；
但若 dock 处于带 KILL_ON_JOB_CLOSE 的 Job Object 中则会被杀，该情形未测。
`CREATE_NO_WINDOW` 与 `DETACHED_PROCESS` 互斥，不能同时使用。
更新路径 `stage.rs` 是同缺陷一并改的，用户只报了图形自动重启。

## ADR-138 弹窗面板的主题色改由发布通道供给

**决定**

新增 `widgets::style::accent()` 与 `sync_accent(cfg, look_epoch)`。
六个面板 painter 一律改读 `style::accent().unwrap_or(ui.visuals().selection.bg_fill)`。
`sync_accent` 在 `render_frame` 里紧跟 `sync_prefs` 调用，按
`(UiAccent, look_epoch)` 记忆化。

**依据**

`accent::apply_visuals` 全仓**只有一个调用点**：`settings_win/shell.rs:37`。
弹窗面板路径从未调用它，所以面板里的 `ui.visuals().selection.bg_fill`
是 egui 自己的默认色，不是用户主题色。
这同时推翻了此前「六处 `paint_glass_accent` 已经走主题色」的说法——
它们读的是同一个未被赋值的字段，控制中心的音量/亮度滑条因此不跟主题色。

不能直接在 `sync_prefs` 里解析：它每帧运行，而 `accent::resolve` 在跟随系统时
要查 DWM（`render.rs` 原注释已就此告警），故做记忆化。

取证：`panels_shot` 新增可选第三参 RRGGBB，并在首张拍摄前发布 accent
（原先 calendar/control 拍在任何 sync 之前，走的是回退色，不能当证据）。
强制 `FF6A00` 后离屏图里启用磁贴与两条滑条同时变橙；默认色下两者同为青绿，
不足以区分，故必须用醒目色相判定。
新增测试 `panels_paint_with_the_published_theme_colour` 锁住两次不同取色发布两个不同值。

**代价**

`accent()` 是进程级 static，离屏 harness 必须显式 `sync_accent` 才有主题色。
跟随系统时，系统色变化要等 `look_epoch` 跳动才生效。
滑条轨道底色与旋钮仍是中性白/灰，未跟主题色（它们是中性件，不是彩色常量）。

## ADR-139 日历面板简洁化：单一导航行、整体玻璃框、过去日期灰化

**决定**

导航从「年标题 + 月标题 + 四个分散箭头」合并为一个居中组
`[«][‹] 年月 [›][»]`，Today 独占右侧；双箭头步进年、单箭头步进月。
星期表头与 6x7 网格套进**一张带描边的玻璃卡片**（radius 14，内边距 8）。
详情由四行压到三行。面板高度 568 -> 486，宽度不变。
本月已过去的日期数字与副标签改中性灰；邻月补位格改用更暗的灰。

**依据**

`Hit::Nav(0..4)` 语义与点击映射未动，只改矩形位置，故交互无回归。
标题中文复用既有 `Year {0}` / `Month {0}` 两键拼接，英文用 ISO 年月，
不新增 i18n 键；预留半宽 48px 保证两种语言都不碰箭头。

灰化范围按「只影响本月」实现：仅当屏上月 == 当前真实月且该日早于今天。
翻到上个月不会整月变灰，补位格保持自己的色调。

补位格原本用 `style.faint()`，而它在深色模式下是 (200,200,210)，
**比 `ink_sub()` 更亮**——离屏图里上月末尾几天比本月过去的日子更抢眼，层级反了。
故补位改用 alpha 96 的中性灰，过去日 alpha 170，确立
今天 > 未来 > 已过去 > 补位 四级。

删掉的独立干支行其年柱月柱已包含在 `lunar_text` 里，属冗余；日柱信息随之移除。

新增测试：紧凑布局仍放得下且箭头不压 Today 与标题；
灰化只作用于当前月的过去日（翻页、补位格、今天本身均不灰）。

**代价**

日柱（如「甲子日」）不再单独显示，需要时得加回。
英文标题为 ISO 年月而非月份名。
灰度 alpha 170/96、玻璃框 radius 14 与内边距 8 均为自选值，未做成配置项。

## ADR-140 浅色玻璃的可读性：加厚子卡片 + 文字与强调色混色

**决定**

浅色模式下三处一起改，深色模式一律不动：

1. `glass_tint()` 的 alpha 由「面板 alpha - 60」改为「面板 alpha + 26」。
   子卡片允许比它所在的面板更厚。深色仍走 -60。
2. `ink_sub()` / `faint()` 的浅色分支改为从主文字向旧灰混色，
   比例 0.65 / 0.72（`color::mix`，与全仓同一套打包）。
3. `paint_glass_accent()` 浅色分支先把强调色向黑混 0.65，
   再以 alpha 214 叠上（深色仍是原色 + 176）。描边保持未改的强调色。

**依据**

新建 `examples/glass_read.rs`：渲染无文字的实心玻璃卡片，
取卡片中心 30% 区域的像素均值当表面色，再算 WCAG 对比度。
**从真实渲染像素采样，不手算混合模型**——文字是不透明的，
glyph 渲染色就等于 ink 精确值，所以只有其后表面需要测。
背景扫平坦亮度 0/32/64/96/128/160/192/224/255。

改动前浅色实测（对比度，需 >= 4.5）：

| 背景亮度 | 表面 | ink | ink_sub | faint | 白字/强调磁贴 |
| --- | --- | --- | --- | --- | --- |
| 0 | 130,131,132 | 4.46 | 1.46 | 1.79 | 5.11 |
| 128 | 151,152,153 | 5.87 | 1.92 | 2.36 | 4.43 |
| 255 | 210,211,211 | 11.30 | 3.70 | 4.54 | 3.03 |

`ink_sub` **全程 1.46–3.70，从未达标**；不是边缘情况，是全程不可读。
`faint` 1.79–4.54 同样几乎全程不过，`ink` 在黑背景端 4.46 压线不过。

根因：tint alpha = 199 - 60 = 139，放了 **45.5% 的背景**过来，
表面落在 130–210 的中灰区——深字浅字都难受的区间。

只压暗文字修不好：卡片内 `paint_glass` 先用原始背景图覆盖面板底，
表面上限因此受**面板自身 78% 不透明度**限制，tint 即使全不透明也只到约 180。
在 163 的表面上要让次要文字过 4.5，它得暗到约 (57,58,68)，
和主文字 (28,28,34) 几乎并成一团，层级会塌掉。
所以必须先抬高表面下限，给三级文字留出对比预算，再适度混色。

改动后浅色实测：

| 背景亮度 | 表面 | ink | ink_sub | faint | 白字/强调磁贴 |
| --- | --- | --- | --- | --- | --- |
| 0 | 210,212,214 | 11.41 | 5.64 | 5.16 | 5.87 |
| 128 | 213,214,217 | 11.67 | 5.77 | 5.27 | 5.78 |
| 255 | 225,226,229 | 13.09 | 6.47 | 5.92 | 5.36 |

四项在全背景范围内均达标且有余量。

强调磁贴走了三轮才修够，中途的失败值得记：
只把 tint 加厚（白字 3.70）、只向黑混 0.30（3.39）、
混 0.55 + 占比 200（4.38）都不够。
原因是 **egui 在线性空间混合颜色**：暗蓝叠到亮灰上，
反变换回 sRGB 后比伽马空间混合更亮、更不饱和，
所以单纯压暗强调色收效甚微，必须同时提高它的占比。
手算线性模型可对上 r 通道（预测 74 / 实测 77），但 g/b 有偏差，
故一律以实测为准。

新增测试锁住三个必须同时在位的关系：浅色子卡片比面板厚（深色相反）、
次要与 faint 确实向主文字混过、混完之后 主 < 次 < faint 的层级仍在。

**代价**

浅色玻璃的透明度明显下降：tint alpha 139 -> 225，
背景占比从 45.5% 降到 11.8%，玻璃纹理在浅色下会很淡。
这是为可读性付的实价，未做成配置项。

浅色强调磁贴被压暗且饱和度下降（橙色主题下偏褐），
色相辨识改由 1.4px 的纯强调色描边承担。

深色模式存在**镜像的同一结构问题**，本轮实测但未修（用户只要求浅色）：
背景亮度 255 时 ink 1.98、ink_sub 1.08、faint 1.35，白字在强调磁贴 3.84。
修它需要对称地把深色 tint 加厚并提亮深色文字，会同样牺牲深色玻璃的透明度。

0.65 / 0.72 / 0.65 / 214 / +26 均为按实测凑出来的自选值，未做成配置项。

## ADR-141 小组件独立深浅主题，并让已存在的面板实时跟随

**决定**

新增自有键 `WidgetTheme`（`[widgets]`，0 浅 / 1 深 / 2 跟随栏体，默认 2），
编码与 `PlateTheme` / `MenuTheme` 一致。新增 `Config::widget_is_dark(system_dark)`。

六处面板取主题的点由 `dock_is_dark` 改为 `widget_is_dark`：
`preload.rs`、`panels_state.rs`（启动台）、`panels_notes.rs`（速记与分组）、
`clicks.rs`（启动台）、`resmon.rs`（卡片点开的面板）。
栏体自身（`render.rs`）、编辑对话框（`item_cmds.rs`）与右键菜单 fallback 不动。

七个窗口（日历 / 控制中心 / 资源 / 计时器 / 速记 / 分组 / 启动台）
各加 `set_dark(bool) -> bool`，只在真的翻转时改字段并把重绘截止拉到当下。
`App::sync_widget_theme()` 每帧把解析结果推给已存在的槽位，返回是否有变化。

设置项落在 外观 › 小组件外观 卡片首行。

**依据**

改前面板没有任何独立选择：全部走 `cfg.dock_is_dark`，栏体是什么色面板就是什么色。

更要紧的是**改主题根本到不了已经建好的面板**。七个窗口的 render 都是
`let dark = self.dark;`，`dark` 在构造时烤进去；
而 `drop_panels_keeping_state` 只有两个调用者——DPI 变化与 CPU 空闲释放设备，
主题变化不在其中。`PreloadPanels` 默认 1，六个面板启动即建好，
所以在改这一版之前，切主题后面板会一直停在出生时的配色直到重启。
这是既存缺陷，不是本次新引入的。

顺带修正 `resmon.rs` 里一条不成立的注释：它说「主题没有缓存，
`theme::is_dark()` 每次都读注册表，所以下一帧自然就对了」。
面板并不重读注册表，用的是自己的 `self.dark`；
控制中心之所以能对，是因为那个磁贴在 `control/input.rs` 里直接写了 `self.dark`。

编码方向有坑：`DockTheme::from_code(0)` 是 **Dark**，
而 `WidgetTheme` 的 0 是 **Light**（随 Plate / Menu）。新增测试把这条钉住。

键必须进 `EXTRA` 不能进 `Key::ALL`：后者被
`ALL.len() == UPSTREAM.len()` 逐项锁死在上游 ini 行序上，混入自有键会破坏往返一致性。

`keys.rs` 原本 598 行，加 5 行就触发 600 行门禁。
按仓库规矩拆文件而不是删注释：把 `impl Key` 的常量块整体移到
`config/key_names.rs`（285 + 325 行）。固有 impl 可以放在 crate 内任意模块，
`Key::PLATE_THEME` 这些路径不受影响。

`sync_widget_theme` 的返回值最初写成 `changed |= w.visible()`，
那会让任何可见面板每帧都请求重绘、把主循环钉在忙态；
改成由 `set_dark` 返回「是否真的翻转」，只有切换那一帧才要求多画一帧。

**代价**

每帧多一次配置读与七次布尔比较，可忽略；但它确实是新增的每帧工作。

启动台是全屏网格而非小面板，这里一并纳入 `WidgetTheme`，
与「小组件」的字面范围略有出入。

编辑对话框仍跟随栏体、右键菜单仍走 `MenuTheme`、设置窗仍走 `UiTheme`，
本次没有统一到 `WidgetTheme`。

**未端到端实测**：用户机器上跑的是旧二进制，本次没有重启它。
证据只有代码走查、配置层测试与设置页离屏图（新选项确实渲染出来），
面板在运行时真的换色这一步尚未在活进程上验证。
### ADR-124 再修订（2026-11-20）：按上游 v2.8.1 恢复非模态预览

**决定**：撤销模态循环。预览回到非模态 popup，但严格按上游 MiniDock v2.8.1
（commit `0e31e5c`）的单一状态机：`g_pv` 等价物是 `preview_item`；主循环用
40 ms 悬停轮询；预览只在「光标在预览内」或「仍悬停原图标」时保留；关闭
用 `Dismiss` 抑制同图标立即重开；popup 不抢鼠标捕获，只绘制并上报点击。

**依据**：上游 `OnHoverTimer` 明确用 `if (g_pv) { if (!inPv && !(hover && hot == pvItem)) ClosePreview(); } else if (...) ShowPreview(hot);`
并用 `T_HOVER` 40 ms 定时器持续推进。模态循环会让 Dock 无法操作，真机反馈
已证伪。实际闪烁根因是三方争抢可见性，不是 popup 必须模态。

**代价**：主循环在悬停期间每 40 ms 醒一次；无悬停时仍保持零帧。非模态 popup
必须严格由主循环单一管理，`PreviewHost` 不再自建定时器或关闭逻辑。

## ADR-142 系统托盘二级页：UIA 枚举 + 屏幕取图标，不读 Explorer 内存

**决定**

点托盘卡片不再模拟 `Win+B` 呼出 Windows 原生浮出层，改为打开自绘面板：
三列网格显示通知区图标，左键通过 UIA `InvokePattern` 唤醒，右键走本程序
自绘菜单（`打开 / 唤醒` / `打开所在文件夹` / `结束进程` / `刷新图标`）。

平台层新增 `tray_ui`：用 UI Automation 枚举 `Shell_TrayWnd` 下的按钮，
自动化 ID 为 `NotifyItemIcon`（Win11）或 `SystemTrayIcon`（Win10）；
隐藏图标要先 invoke 溢出箭头，读完 flyout 再收起。图标像素从按钮的物理
矩形 `BitBlt` 到 DIB，四角背景色推 alpha。进程归属用
`Shell_NotifyIconGetRect` 对所有顶层 / 消息窗口的 `uID 0..15` 做矩形匹配，
再用 `QueryFullProcessImageNameW` 取 exe；没有匹配到的系统图标不显示进程动作。

**依据**

联网检索（2026-11-20）：Microsoft Dev Blog「Enumerating notification icons via
UI Automation」给出通知区按钮与溢出区的 UIA 遍历法；同站后续文章明确
「不显示 flyout 就无法枚举隐藏图标」，Win11 24H2 还允许用户隐藏箭头。
另一份跨平台自动化实现说明 Win11 XAML 托盘不给 HICON、UIA `ProcessId`
不返回图标宿主，公开可行路径是 `Shell_NotifyIconGetRect` 矩形匹配。
`ToolbarWindow32 + ReadProcessMemory` 要匹配 Explorer 位数和内部结构，
且仓库 `sysact.rs` 早已注明不用跨进程读内存，因此不采用。
实测本机 Win11 的 XAML 托盘按钮 `AutomationId` 与 `ClassName` 均为空，
故白名单增加「两字段皆空、且不是任务栏应用按钮」这一类；溢出窗口的内容
桥也不是固定类名，改为枚举子窗口找 `DesktopWindowContentBridge`，UIA 树
可能在窗口出现后仍为空，故 120 ms 重试四次。本机 `Shell_NotifyIconGetRect`
对 XAML 按钮全部匹配失败，另加 tooltip 与运行中进程显示名/EXE 名的回退；
该回退只是尽力而为，同名实例只取第一个。
托盘面板只显示第三方图标：数字 `AutomationId`、Shell 窗口类以及内置
Wi-Fi / 蓝牙 / 音量 / 电池 / 通知 / 输入法 tooltip 一律过滤；溢出箭头
名称随版本变成「通知 V 形」，也纳入纯函数识别。

**自动刷新（2026-11-20）**

隐藏手动「刷新图标」按钮与菜单项。启动即订阅任务栏 UIA 结构变化和
Name / BoundingRectangle 属性变化，事件在专用 STA 线程泵送，250 ms 去抖后
重枚举；自枚举展开 flyout 的 2 s 内忽略回环事件。本机探针确认订阅成功但
Win11 XAML 开合 flyout 不触发事件，所以面板打开时保留 15 s 低频轮询兜底。

**闪退修复与事件扩展（2026-11-20）**

WER 报 `0xc0000374`（堆损坏），从加入 UIA 事件订阅的版本开始。根因是事件
注册路径：任一注册失败时提前返回，已注册 handler 的 COM 对象随即被释放，
但 UIA 仍持有指针；后续回调写已释放内存。属性回调的 VARIANT 也带宿主生命周期。
改为任何路径都先 `RemoveAllEventHandlers` 再释放 handler，并移除属性回调，
只订阅无 payload 的 UIA 事件：结构变化、布局失效、异步内容加载、tooltip
打开/关闭、通知、系统警报、菜单打开/关闭、窗口打开/关闭、XAML fragment root
失效。事件只唤醒主线程，250 ms 去抖后重枚举。

**代价**

- 隐藏图标枚举必须短暂展开 flyout；60 ms 轮询最多等 600 ms，速度受 Shell
  时序影响。展开失败时仅显示当前可见图标，不报错。
- UIA 元素不能跨轮复用；点击时重新枚举并按 class + 自动化 ID + 名称前缀 +
  矩形打分匹配。tooltip 动态变化仍能命中，同名图标只靠位置区分。
- 屏幕抓图标依赖图标当前未被其它窗口遮挡；遮挡时 alpha 退化，面板显示
  占位符。不再有「原生右键菜单」，只有本程序的三个动作。

**验证**

`cargo test --workspace --lib --tests` 全绿；`scripts/build.sh --gate` 通过；
`package.sh --release` 产出 `dist/`。实机托盘枚举受登录会话 UIA 树状态影响，
尚未在用户运行的实例上端到端验证。

### ADR-124 再修订（2026-11-20）：预览锚定图标 + 过桥宽限

**决定**：预览位置按 hover 图标的实际屏幕矩形计算，而非整个 Dock 窗口矩形。
底部边缘使用 `icon.top - popupH - 10`，其它边缘同理翻转。离开两个表面后给
180 ms 过桥时间；期间进入预览即取消，直接移到另一图标则关旧预览并重新计时。

**依据**：上游 v2.8.1 用 `IconScreenRect(idx)` 做锚点；我们此前用窗口原点，
放大余量和窗口内边距制造了额外空白，光标离开图标后到不了预览就被关掉。
真机反馈「不闪了但没机会选择」与该几何差异一致。

**代价**：多一个 App 级时间戳；悬停期间 40 ms 轮询本来就在跑，无额外定时器。
过桥期让误移出后的关闭晚 180 ms，属于可接受的交互延迟。

### ADR-124 再修订（2026-11-20）：预览由图标放大出场

**决定**：预览 popup 以悬停图标的实际屏幕矩形为起点，160ms ease-out 放大
并移动到目标位置；动画期间每帧更新 DWM 缩略图目的矩形与 GDI 标题带，标题
继续水平/垂直居中。单窗口预览尺寸提升到 480×300。

**依据**：用户反馈预览太小、希望窗口从图标过渡出来以占用更多画面。放大
起点用图标矩形而非 Dock 窗口矩形，视觉上从图标“长出来”；DWM thumbnails
的 rcDestination 是客户区坐标，必须随 SetWindowPos 同步更新，否则动画中
缩略图会错位。

**代价**：动画期间主循环 16ms 唤醒，160ms 后恢复 40ms 悬停轮询；多一次
DWM 属性更新/帧。预览尺寸增大占用更多屏幕，工作区仍会等比收缩。

### ADR-124 再修订（2026-11-20）：预览列表与逐窗口关闭

**决定**：`PreviewMode=1` 从网格改为单列窗口列表，标题左对齐、行 hover 高亮、
右端关闭按钮。缩略图模式保留标题带居中，并在每格标题头放关闭按钮；中键点
任意格子也关闭该窗口。视觉布局与 GDI 绘制拆到 `preview_visual` 模块。

**依据**：用户要求预览更好用。上游 v2.8.1 的 `PvProc` 同时提供标题列表、hover
高亮、右上角关闭按钮与中键关闭；跨平台缩略图只是展示层，不应限制交互。
拆分模块是为了把 host 文件压在 600 行门禁内。

**代价**：预览事件从单个 HWND 改为 `Pick`/`Close` 两类；关闭窗口用
`PostMessage(WM_CLOSE)`，属于协作式关闭，顽固窗口不会强制结束。


## ADR-143 系统托盘原生菜单与事件补全

**决定**

托盘二级页右键菜单新增「原生菜单」：通过 `IUIAutomationElement3::ShowContextMenu`
调起应用自己的托盘菜单；不支持该接口的控件回退到图标中心真实右键点击。
保留自绘磨砂菜单承载打开 / 唤醒、打开所在文件夹、结束进程。
Hook 扩展为主/副任务栏 + overflow 窗口的结构变化、布局失效、异步内容、
tooltip、通知、系统警报、菜单、窗口、文本变化、invoke、fragment root 失效，
每 2 秒检查窗口集合和 `HKCU\Control Panel\NotifyIconSettings` 的写入时间，
Explorer 重启或系统「选择性图标」变更时自动重订阅并唤醒面板刷新。
自绘磨砂菜单是原生菜单背景替换的可行方案；原生菜单由外部进程绘制，
跨进程换肤需要代码注入或窗口子类化，不做。

**依据**

Microsoft UIA 文档：`IUIAutomationElement3::ShowContextMenu` 是控件公开的
上下文菜单入口；对 XAML 托盘控件发送 `WM_CONTEXTMENU` 到任务栏 HWND 不会
到达控件。检索到的 Win11 XAML overflow 实践是 `ShowWindowAsync` 让 flyout
可见，再调用 `ShowContextMenu`，结束后隐藏 flyout。ADR-142 已确认 UIA 不提供
图标所有者与 HICON，事件只能作为变更信号，不能当作内容模型。

**代价**

- 原生菜单外观由应用决定，Dock 不能改其背景；本程序只替换自己的菜单。
- `ShowContextMenu` 需要重新枚举并短暂打开 overflow flyout，可能有轻微闪动。
- 事件订阅覆盖多个窗口与注册表轮询，事件经 250 ms 去抖；自枚举后 2 s
  内忽略事件避免循环。原生菜单是否出现仍取决于应用 provider 实现。

**验证**

`scripts/build.sh --gate` 全绿，`package.sh --release` 出包。未对所有第三方
托盘应用逐一真机点开原生菜单；provider 不支持时按设计回退真实右键。


## ADR-144 托盘图标只取系统托盘像素

**决定**

取消以 owner EXE 调 shell image list 获取图标的路径。托盘面板显示的每一个
图标都从 UIA 报出的系统托盘按钮物理矩形直接 `BitBlt` 抓取；EXE 路径只用于
「打开所在文件夹」和「结束进程」。抓屏必须在 overflow flyout 仍可见时完成；
关闭 flyout 后隐藏按钮像素消失，不能再取。

**依据**

上游行为要求显示系统托盘当前实际图标。应用的托盘图标可运行时替换，EXE
的 shell icon 只是安装时的静态图标，两者可能不同。ADR-142 已确认 UIA 不提供
HICON；ADR-143 的 150% DPI 修正让边框中位数估背景可用，不再需要 EXE 兜底。

**代价**

- 图标被其它窗口遮挡、RDP/虚拟机 GDI 失败时只能显示占位符，不再有 EXE
  静态图标兜底。
- 每次刷新都要抓屏，隐藏图标要求短暂展开 overflow flyout。

**验证**

活进程枚举：18 个图标全部来自抓屏，`missing=0`；本机 32x32 / 40x40 位图
均有非透明像素。门禁与 release 出包通过。


## ADR-145 原生托盘菜单用真实右键，否决跨进程注入换肤

**决定**

「原生菜单」不再调用 `IUIAutomationElement3::ShowContextMenu`。UIA 只用于
重新定位图标当前屏幕矩形，然后 `SendInput` 下发真实右键按下/抬起。
隐藏图标先展开 overflow 并保持可见到菜单关闭。跨进程子类化 / DLL 注入不实现；
原生菜单背景不能安全替换，只有 Dock 自己的磨砂菜单提供替换外观。

**依据**

用户实测 `ShowContextMenu` 在第三方托盘 provider 上停在显示步骤，不能作为
可靠入口。`WM_CONTEXTMENU` 到 XAML 任务栏 HWND 也无效。真实右键是用户本来
触发菜单的路径，不依赖 provider 的实现细节。跨进程换肤需要把 DLL 注入每个
菜单宿主并子类化 #32768 / XAML popup，涉及位数匹配、UIPI、Explorer 重启、
杀软拦截与进程崩溃风险；为外观收益引入进程注入不可接受。

**代价**

- 会移动光标并在目标图标上产生真实右键输入，菜单由应用自己弹出。
- 无法改变第三方菜单背景；需要统一外观时只能使用 Dock 自绘菜单。
- 隐藏图标的 flyout 会保持可见直到用户关闭菜单；下次刷新收起。

**验证**

`SendInput` 分两次发送，按下与抬起间隔 30 ms；UIA 找不到图标时不注入输入。
`build gate` 与 `release package` 通过。未在全部第三方应用上逐一真机验证菜单。


## ADR-146 用户坚持启用跨进程菜单 Hook DLL

**决定**

推翻 ADR-145 的否决。新增 `nooksill-menu-hook` cdylib：Dock 启动时从 exe
同目录加载最新的 `nooksill-menu-hook*.dll`，调用导出 `install(bg)` 安装全局
`WH_GETMESSAGE` hook。Windows 将 DLL 映射进所有 GUI 进程；各进程在自己的
hook 回调里识别 `#32768` 菜单窗口并用 `SetWindowLongPtrW(GWLP_WNDPROC)`
子类化。`WM_ERASEBKGND` 与 `WM_PRINTCLIENT` 用 Dock 传来的 GDI `COLORREF`
填充；`WM_NCDESTROY` 恢复原窗口过程。背景色跟随 `MenuTheme`：深色
`0x0021262B`，浅色 `0x00F4F6F8`。DLL 故意不在 Dock 退出时卸载，避免其它
进程仍持有子类窗口过程指针。

**依据**

用户明确坚持跨进程子类化 / DLL 注入方案。检索确认 `SetWindowsHookExW` +
`WH_GETMESSAGE` + `hmod` + `dwThreadId=0` 会把包含 hook 过程的 DLL 映射进
所有 GUI 进程；hook 进程内再 `SetWindowLongPtrW` 是跨进程子类化的标准路径。
`ShowContextMenu` 在第三方 provider 上卡住，真实右键只负责调起；背景替换
只能由菜单窗口所属进程完成。

**代价**

- 全局 hook 会被安全软件识别为注入行为；所有 GUI 进程都会加载该 DLL。
- 只处理 Win32 菜单类 `#32768`，XAML / owner-drawn 菜单可能不生效。
- Dock 更新必须同时分发 `nooksill-menu-hook.dll`；缺 DLL 时降级为应用原背景。DLL 带版本号发布：全局 hook 会把 DLL 映射进其它 GUI 进程，固定文件名会被锁定，无法覆盖。
- DLL 生命周期跟随系统 hook；退出时若其它进程菜单仍在，窗口过程地址必须
  保持有效，因此不主动 `FreeLibrary`。

**验证**

`build gate` 全绿；release 产物包含 exe、sha256 与 hook DLL；DX 6 秒启动
无 WER 崩溃。未逐一验证所有应用菜单外观。


## ADR-147 托盘动作只接受严格同一图标

**决定**

`uia::activate` 与 `uia::action::show` 在重新枚举后不再只按 identity
score 取最高项。新增 `same_icon` 硬门槛：可见/隐藏表面必须一致，可见图标
中心距快照不超过 24 px，label 完全相同或首行相同；只有动态 tooltip 才允许
前 4 字符相同且 class / automation id 同时一致。系统按钮先由
`is_tray_button` 排除，隐藏图标只在 flyout 内匹配，不再拿可见按钮凑数。

**依据**

用户反馈点击托盘图标仍会选中系统任务栏组件。原匹配只看分数，
空 class / 空 automation id 的 Win11 XAML 按钮都能拿到基础分，
相近 label 或位置足以让系统组件胜出。微软 UIA 实践也建议对 overflow
按钮按名称定位后取实时矩形再点击，不能复用 UIA 元素。

**代价**

- tooltip 整行变化且前缀不同的图标不会命中，需要刷新快照后再操作。
- 隐藏图标必须先展开 flyout，失败时动作直接取消，不会退而点击可见区。

**验证**

单测覆盖同名/首行/动态 tooltip 命中、不同 label 同位置拒绝、
overflow 与可见不互配。门禁与 release 出包通过。


## ADR-148 先展开系统托盘再抓图标

**决定**

不采用上游方案。`uia::enumerate` 改为先确保 Windows 原生通知区域处于展开态：
找到 overflow 窗口则直接复用；否则调用 chevron 并轮询可见 flyout。
`FlyoutGuard` 在整个枚举期间保持展开态，所有可见与隐藏按钮的像素都在
展开后抓取，函数退出时恢复。原来「先抓可见图标、再展开隐藏区」的顺序废弃。

**依据**

用户实测指出：系统托盘图标必须在原任务栏展开后才能正常获取。网络调研确认
Win11 XAML 托盘控件没有公开 HICON，`UIAutomationElement3::ShowContextMenu`
也不可靠；抓屏是获取运行时图标像素的可行路径。若抓屏时系统托盘未展开，
可见按钮的 GDI 抓图可能取不到正确图标。上游 MiniDock 的既有做法不作为依据。

**代价**

- 每次枚举会短暂展开系统托盘 flyout；已有 flyout 时复用但不改变用户状态。
- 展开失败不再抓图，避免用未展开态的错误像素污染面板。
- 枚举耗时增加最多约 600 ms 的窗口轮询与 4×120 ms 的 UIA 树就绪重试。

**验证**

活进程探针：展开后 17 个图标，`missing=0`、`empty=0`；可见 32x32、
隐藏 40x40 位图均非空。`build gate` 与 `release package` 通过。

**不展开的替代方案（未实现）**

网络调研 Microsoft Learn 的 Taskbar / `Shell_NotifyIcon` 文档确认：第三方图标
通过 `NIM_ADD` / `NIM_MODIFY` 注册或更新，`NOTIFYICONDATA.hIcon` 就是当前
图标。已启用的全局 DLL hook 可额外拦截 `Shell_NotifyIconW`，在 `NIF_ICON`
时把 `hIcon` 经 `GetDIBits` 复制并缓存，以 `hWnd + uID / guid` 为键，
再用 `Shell_NotifyIconGetRect` 与 UIA 按钮对齐。这样不需要展开托盘。
代价是只能捕获 hook 生效后的 `NIM_ADD` / `NIM_MODIFY`；Dock 启动时已经
注册且长期不更新的图标拿不到初始位图，系统自绘图标也不走这个 API。
因此当前版本仍采用展开后抓屏，替代方案留待后续按需实现。


## ADR-149 完全脱离原生任务栏的托盘图标

**决定**

托盘图标不再通过 UIA、任务栏按钮抓屏或展开 flyout 获取。全局 Hook DLL
在 `Shell_NotifyIconW` 的 IAT 入口拦截 `NIM_ADD` / `NIM_MODIFY` /
`NIM_DELETE`，从 `NOTIFYICONDATAW.hIcon` 复制 48x48 RGBA，连同 tooltip、
owner HWND、uID、callback message、GUID、PID 与 EXE 写入共享缓存。
Dock 只读缓存构建面板；点击与原生菜单通过回调消息发给应用窗口。
旧 UIA 与 flyout 事件模块退出编译。

**依据**

用户要求只有一个：完全脱离原生任务栏实现。Microsoft Learn 文档确认
`Shell_NotifyIconW` 的 `NOTIFYICONDATAW.hIcon` 是应用注册到通知区的图标，
`NIM_MODIFY` 会更新图标，回调消息负责点击/右键。抓屏与 UIA 都会碰触任务栏
或要求展开，不能达到该要求。全局 `WH_GETMESSAGE` hook 已用于菜单子类化，
可继续作为 DLL 注入载体；IAT patch 避免改写函数 prologue。

**代价**

- 只能看到 hook 生效后注册或更新的图标；缓存跨会话持久化，但首次启用前
  已经注册且不再 `NIM_MODIFY` 的图标不会被补录。
- `NIM_DELETE` 同步删除；进程异常退出遗留项由 Dock 按 PID 存活状态过滤。
- IAT patch 只覆盖静态导入 `Shell_NotifyIconW` 的模块，动态 `GetProcAddress`
  调用不在覆盖范围。
- 点击改为发送应用回调消息，不再注入真实鼠标；依赖应用正确响应回调。

**验证**

真实 `Shell_NotifyIconW(NIM_ADD)` 探针：缓存 `count=1`、48x48 位图
`opaque=1747`，PID/HWND/uID/callback 均正确。`NIM_DELETE` 同步删除，
进程退出遗留项按 PID 过滤。`build gate` 与 `release package` 通过。

## ADR-150 上游对照：Shift 修饰键与射频探测线程

**决定**

Dock 的 force-click 只读 `WM_LBUTTONDOWN` 的 `MK_SHIFT`，不再调用
`GetKeyState(VK_SHIFT)`。控制中心 WiFi / 蓝牙 / 定位的开关和状态读取统一
提交到 `nooksill-platform::radio` 的懒启动后台线程；结果按序号写入共享槽，
`WM_APP+4` 唤醒面板，过期回复丢弃。`SbMaxAvoid` 保持兼容键，不补实现。

**依据**

上游 [PR #10](https://github.com/wang01116/MiniDock/pull/10) 修过同类问题：
线程键盘队列里的 Shift 残留会让普通点击误判为新开实例，改为读鼠标消息的
修饰位。Microsoft Learn 的 [GetKeyState](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getkeystate)
说明它反映线程读取键盘消息时的虚拟状态，会忽略发给别的程序的按键；
[Responding to Mouse Clicks](https://learn.microsoft.com/en-us/windows/win32/learnwin32/mouse-clicks)
明确 `wParam` 携带本次点击的 `MK_SHIFT`。本项目 Dock 窗口用 `MA_NOACTIVATE`，
键盘消息进前台应用线程，所以队列状态尤其可能陈旧。

WinRT 的 [并发文档](https://learn.microsoft.com/en-us/windows/apps/develop/cpp-winrt/concurrency)
要求 UI 线程用异步等待而不是阻塞 `get`；[Old New Thing](https://devblogs.microsoft.com/oldnewthing/20220415-00?p=106486/)
也指出阻塞 UI 线程会让界面挂起。上游 v2.8.0 把 WiFi / 蓝牙开关、状态轮询和
蓝牙等待移入后台并去掉等待期间的消息重入。本项目 `radio::wait` 是
600×10 ms 自旋，一次蓝牙开关最多涉及三轮 WinRT 等待，而原调用点位于
控制中心窗口过程内。

顶部状态栏整组已在 ADR-087 决定不移植；`PORTING.md` 与 `CONFIG.md`
均标为只存不用，`SbMaxAvoid` 无消费者不是遗漏。

**代价**

- 射频状态改为异步到达，磁贴会比点击晚一帧或几帧更新；不再有同步成功反馈。
- 进程生命周期内多一个懒启动、空闲阻塞在 channel 上的 worker 线程。
- 过期回复按序号丢弃；发送失败时面板保留旧状态，不额外报错。
- `WM_APP_RADIO` 取 `WM_APP+4`，避开 Dock 已用的 `+1..3`。

**验证**

`shift_comes_from_mouse_flags` 用 `MK_SHIFT` 位验证 force 来源；
`radio_bridge_ignores_stale_replies` 验证乱序回复不会回滚状态。
`./scripts/build.sh --gate` 全通过；`./scripts/package.sh --release`
产出 `dist/NookSill-2.0.1-win64.exe`，sha256 `7eb78e11485c846aee4e051697a8ef984651bfe9a4723bb2c05533a0f83ba0e9`。
真机射频开关未在本环境执行，后台线程只做了编译与状态机单测。

## ADR-151 磨砂卡片上的次要文字对比度

**决定**

小组件日期与面板次要文字改为不透明、接近主文字的灰度；控制中心关闭态
磁贴的图标使用主文字色，不再使用强调色作为前景。强调色只留给开启态填充
和边框。新增 `color::contrast_ratio` 作为测试基准，目标为 AA 4.5:1。

**依据**

Microsoft 的 [Acrylic 指南](https://learn.microsoft.com/zh-cn/windows/apps/design/style/acrylic)
提醒自定义色调/不透明度会影响可读性，且不推荐在亚克力上放强调色文本；
[WCAG 2.1 1.4.3](https://www.w3.org/Translations/WCAG21-20190311/) 要求普通文本
至少 4.5:1。旧 `PanelStyle::ink_sub` 深色值 `(162,166,180)` 对典型磨砂卡片底色
`(60,62,70)` 只有 4.39:1；小组件日期还带 alpha 与偏绿色调，在强调色栏体上更淡。
用不透明中性色后，深色面板次要文字提升到约 7:1，日期与关闭态标签提升到
约 7-12:1；层级仍由字号与填充承担，不靠压低 alpha。

**代价**

- 次要文字与主文字的明度差缩小，层级更多依赖字号而不是颜色深浅。
- 对比度断言使用代表性磨砂底色，而不是任意壁纸；玻璃 tint 已提供暗/亮底噪保护。
- `nooksill-core::color` 多一个仅供测试和校验使用的纯函数。

**验证**

新增 WCAG 端点、日期/标签对比度和关闭态前景色单测。
`./scripts/build.sh --gate` 全通过；`./scripts/package.sh --release`
产出 `dist/NookSill-2.0.1-win64.exe`，sha256 `0582a6c56006ec3801f3e8e5c7a0f000f1e8df98cb45ed2e1a39accd619078fc`。
未做真机截图复核，色值以代表性底色与 WCAG 计算为依据。

## ADR-152 托盘缓存消费端收口

**决定**

托盘面板只消费 `Shell_NotifyIconW` Hook 缓存：`TrayUiIcon` 删除 UIA 遗留
字段，未参与编译的 UIA / 抓屏 / owner / events 源文件删除。显示层按首次
注册 `stamp` 稳定排序，过滤 Dock 自身图标；空 tooltip 回退为 EXE 文件名，
再回退为「系统托盘」。Hook 的 `commit` 用 RAII 锁，任何提前返回都释放互斥。
日期与关闭态标签再提亮一档，关闭态文字不再依赖次级墨色。

**依据**

Microsoft 的[通知区域文档](https://learn.microsoft.com/en-us/windows/win32/shell/notification-area)
确认图标由 `hWnd + uID` 或 GUID 标识，`NIM_MODIFY` 更新已有图标，`NIF_TIP`
是可选字段但推荐提供；系统没有公开 API 给出与 Explorer 完全一致的排序。
因此目标改为稳定可预测：保留首次注册顺序，图标更新不跳位。代码核查发现
`commit` 的 `slot_for` 失败分支会在持锁状态下直接返回，后续写入会永远卡在
同一命名互斥上；同时 `enumerate` 会把 Dock 自己的托盘图标和空 tooltip 项
一并显示。

**代价**

- 排序是首次注册顺序，不承诺与系统托盘的排列一致；这是 Windows 没有公开
  顺序 API 的必然结果。
- 空 tooltip 回退到 EXE 文件名，可能不是应用的正式显示名。
- 旧 UIA 方案的历史留在 ADR-142..148，代码文件被删；不再保留可切换实现。
- 次级文字进一步接近主文字，视觉层级更多依赖字号。

**验证**

新增托盘排序、EXE 名回退、自身过滤、首次 stamp 保持与关闭态文字单测；
对比度单测继续覆盖日期与标签。`./scripts/build.sh --gate` 全通过；
`./scripts/package.sh --release` 产出 `dist/NookSill-2.0.1-win64.exe`，
sha256 `9e84028ab299788ed2daa5da06d6b4f57071d9f2528a26a5ae7579bf1f8523cf`。
真机托盘顺序与图标更新未在本环境复核。

## ADR-153 空托盘缓存的自愈

**决定**

全局 Hook 安装完成后广播 `TaskbarCreated`，让启动前已注册托盘图标的应用
重新调用 `Shell_NotifyIcon` 注册，从而被 Hook 捕获。修复 `TrayCache::read_sequence`
的 12/20 字节头错位，以及 `read()` 只解出前 `count` 个槽位而漏掉后面已用
槽位的问题。打包脚本在版本 DLL 被占用时改产出带时间戳的副本。

**依据**

用户实测「没有发现任何托盘图标」。本机缓存核查：3 个 used 槽位中两个是
已退出的旧 NookSill 进程，一个是当前 Dock 自身；过滤自身后确实为空。
ADR-149 已接受「Hook 生效前注册的图标不补录」，但直接后果是面板可能永远
为空，不能只当成可接受代价。Microsoft [任务栏文档](https://learn.microsoft.com/en-us/windows/win32/shell/taskbar)
说明 Shell 广播 `TaskbarCreated` 时，应用应重新添加图标；这是不需要 UIA
或抓屏的公开路径。缓存头是 `magic/version/count/sequence` 共 20 字节，
旧 `read_sequence` 读 12 字节后又把 4 字节当 8 字节解析，永远返回 `None`；
`write()` 保留槽位位置而 `read()` 按 used 数量截断，二者也不一致。

**代价**

- 广播会让已运行应用重新注册托盘图标；个别应用可能有短暂闪烁，但不触碰
  任务栏结构，也不恢复已否决的 UIA/抓屏路径。
- 带时间戳的 Hook DLL 会累积在 `dist/`；加载器按修改时间选最新的一个。
- 旧缓存里的失效槽位仍占位置，直到下一次对应注册覆盖。

**验证**

单测覆盖 20 字节头、后续槽位解码与首次 stamp 保持。实机广播
`TaskbarCreated=49352` 后，缓存从 3 条失效项变为 7 条，包含 Clash Verge、
Wallpaper Engine、系统音量与蓝牙图标。`./scripts/build.sh --gate` 通过；
`./scripts/package.sh --release` 产出 `dist/NookSill-2.0.1-win64.exe`，
sha256 `90e5995d37d56acfdca9fc375a8ab33b2b56ab89c74322849ff8a94ed571de32`，
Hook DLL 因进程占用输出为时间戳副本。

## ADR-154 托盘覆盖率的后加载模块与过滤修正

**决定**

Hook 在每条消息上以 1 秒节流重新枚举进程模块，补patch启动后才加载的
DLL；模块数组按 `EnumProcessModules` 的实际大小分配，不再固定 256。
显示层不再因为注册项没有像素或回调而丢弃它：无像素画占位，无回调只
禁用动作。进程查询被拒绝时按存活处理，避免受保护进程图标消失。

**依据**

用户反馈「获取显示的系统托盘不全」。代码审查确认 `PATCHED` 一次性布尔
让后加载模块永远不被 patch，`256` 个模块上限会截断大型进程；消费端又把
`callback_message == 0` 或 `width == 0` 的注册直接过滤掉，`OpenProcess`
失败也一律当作进程已退出。Microsoft 的 `Shell_NotifyIconW` 文档确认
`NIF_ICON`/`NIF_MESSAGE` 都是可选 flag，缺少它们不等于图标不存在。

**代价**

- 每次模块重枚举有少量开销，已限制为每进程每秒一次。
- 无像素图标以 `?` 占位，可能与真实图标不一致；至少保留名称与菜单入口。
- 受保护进程按存活处理会让失效项多留一段时间，直到下一次注册覆盖。
- 32 位进程和动态 `GetProcAddress` 调用仍不在覆盖范围（64 位 DLL 无法
  注入 32 位进程）。

**验证**

新增无像素注册可见、受保护进程存活与后加载路径的单测。
`./scripts/build.sh --gate` 通过；`./scripts/package.sh --release` 产出
`dist/NookSill-2.0.1-win64.exe`，sha256
`a87cb406c6db2e240a2f140f9fa2e3f27ab25c14760034f73a0316945b25f6c7`。
本机缓存已有 9 槽，含 Clash Verge、Wallpaper Engine、Ghost Downloader 与
系统音量/蓝牙；后加载模块补齐效果需重启 Dock 后实机复核。

## ADR-155 内置托盘过滤与面板尺寸自适应

**决定**

托盘快照过滤所有由 `explorer.exe` / `ShellExperienceHost.exe` 注册的图标；
不再恢复 UIA 时代的 AutomationId、窗口类和「通知 V 形」识别。面板列数按
图标数量从 3 增到 4、5，先变宽再保留五行上限；`+N` 只在超过 `列数×5`
时出现。绘制、命中与窗口尺寸共用同一套 `columns_for/visible_count`。

**依据**

用户反馈系统自带图标仍被获取。本机缓存核查：音量、蓝牙、网络等条目 owner
EXE 均为 `C:\WINDOWS\Explorer.EXE`；Microsoft 支持文档也把网络、音频、电池、
时钟和通知列在通知区域的系统项里。这些图标不是应用注册，过滤宿主进程即可
覆盖多语言 tooltip，不必维护随时变化的名称表。ADR-142 的 tooltip/EXE 维度
思路保留，但自动化字段规则已被 ADR-149/152 否决，不再恢复。

尺寸方面，`COLS=3`、`MAX_ROWS=5` 导致 16 个图标就进入 `+N`，而屏幕纵向空间
往往比横向更紧。Microsoft 的 `SetWindowPos` 文档确认 cx/cy 以像素指定窗口
尺寸；本项目已有 `set_icons` 在行数变化后 resize + 重定位，沿用该路径即可，
不需要改全局 `placement.rs`，也不改 DPI 重建策略。

**代价**

- 若有第三方图标借 Explorer 宿主注册，会被一并过滤；本机未观察到这种情况。
- 最多显示 25 个图标；超过后仍用 `+N`，避免面板无限变宽。
- 面板宽度随数量变化，点击后位置会按保存的 anchor 重算，可能有一次跳动。

**验证**

新增 shell 宿主过滤、列数/宽度/可见数单测。本机缓存按新规则过滤后保留
Wallpaper Engine、Clash Verge、Ghost Downloader 与探针，系统音量/蓝牙/
网络项全部移除。`./scripts/build.sh --gate` 通过；`./scripts/package.sh --release`
产出 `dist/NookSill-2.0.1-win64.exe`，sha256
`0f5e6c773c56ba93fabf258dc2bf5d6cd5c3954006af76440b43283aa0a089ff`。
真机面板尺寸需重启 Dock 后复核。

## ADR-156 注入进程自 PIN 防止关闭 Dock 连带退出应用

**决定**

DLL 被注入到某个 GUI 进程、第一次进入 `hook_proc` 时，为该进程额外
`LoadLibraryW` 自身一次并永久持有句柄。Dock 退出后即使 Windows 移除全局
hook、释放 hook 引用，DLL 仍映射在已注入进程里，IAT thunk 和菜单窗口过程
地址保持有效。该全程引用由 DLL 内部管理，Dock 侧原有的加载句柄保持不变。

**依据**

用户反馈关闭 Dock 后被 Hook 应用一起退出。代码核查发现真正的悬垂点是
`notify.rs` 写入各模块 IAT 的 `hooked_notify`，没有恢复路径；ADR-146 只保证
窗口过程地址有效，未覆盖 IAT。Microsoft 的《Using Hooks》明确：全局 hook
的 DLL 由系统隐式 `LoadLibrary` 到各进程，`UnhookWindowsHookEx` 不能替其它
进程 `FreeLibrary`；安装进程退出会触发系统移除 hook。因此被注入进程必须
自己持有第二份模块引用，才能兑现 ADR-146 的「常驻」意图。

**代价**

- DLL 常驻每个已注入 GUI 进程直到该进程退出；保留少量虚拟地址，无法在
  Dock 存活期热替换同一文件名，仍需 `package.sh` 的时间戳副本。
- 菜单换肤在 Dock 退出后失去配置来源，使用最后一次 BG 值；不再更新缓存。
- 自 PIN 在 `hook_proc` 而非 `DllMain` 中执行，避免 loader lock 内加载 DLL；
  若首次消息前进程已退出则自然无引用。

**验证**

`pin_self_runs_once` 校验 OnceLock 幂等，`build gate` 通过。真机退出关联仍
需用户复核：关闭 Dock 后第三方应用应继续运行。`./scripts/package.sh --release`
最终通过，产物 sha256
`95a81e4a0d0ae649636a32096596bb9e83c82f54b61a5274bafd66108c8835f0`
（包含本轮与 ADR-157 的网格改动）。

## ADR-157 托盘网格改为五档阶梯

**决定**

托盘面板网格固定为 1×1、1×2、1×3、2×2、2×3 五档，按图标数量递增选用；
超过 6 个只显示前 6 个，footer 写 `+N`。单列面板最小宽度 220 pt，避免
标题与底部提示被压窄。绘制的 `cell_w`、窗口尺寸与命中矩形全部取自同一
`grid_for`。ADR-155 的 3/4/5 列和 25 个上限作废。

**依据**

用户明确给出五档形状。上一版用 3→4→5 列、5 行上限，1 个图标仍占三列宽、
16 个图标就变四列，既不符合期望的紧凑阶梯，也让窗口尺寸跳变不直观。
五档表格驱动没有配置键，尺寸与命中同源，避免 ADR-155 留下的错位风险。

**代价**

- 最多显示 6 个图标，超过必须用 `+N`；不再支持一屏查看更多。
- 单列时宽度不再等于 `CELL_W + padding`，留白较多，但文字可读。
- 图标数在阈值附近变化时窗口宽高都会跳动，已有 anchor 重定位路径会处理。

**验证**

`grid_follows_the_five_step_ladder` 与 `grid_width_and_height_follow_the_ladder`
覆盖五档尺寸；`build gate` 通过；`./scripts/package.sh --release` 产出
`dist/NookSill-2.0.1-win64.exe`，sha256
`95a81e4a0d0ae649636a32096596bb9e83c82f54b61a5274bafd66108c8835f0`。
真机面板尺寸需重启 Dock 后复核。

## ADR-158 托盘网格覆盖到 4x4

**决定**

把 ADR-157 的五档网格扩展为 1×1、1×2、1×3、2×2、2×3、2×4、3×3、
3×4、4×4 九档；每档取能容纳图标数的最小格数，超过 16 个显示 `+N`。
`panel_w/panel_h/visible_count` 与绘制、命中仍共用 `grid_for`。

**依据**

用户要求继续优化不同图标数的网格。五档在 7 个图标就进入 `+N`，而实际
常见后台应用超过 7 个；按最小容纳格数逐级增长，能减少空格与 `+N`，且
4×4 高度约 394 pt、宽度约 494 pt，仍在常见工作区内。ADR-157 的 6 个上限
作废。

**代价**

- 面板最大 4×4，超过 16 个仍需 `+N`。
- 9 个图标会从 2×4 收窄成 3×3，宽高都会跳变；anchor 重定位已处理。
- 4 列时单元格宽度不变，面板变宽；窄屏上仍由 placement 夹取位置。

**验证**

`grid_follows_the_full_ladder` 覆盖九档与 16 个上限，
`grid_width_and_height_follow_the_ladder` 覆盖宽高变化；`build gate` 通过；
`./scripts/package.sh --release` 产出 `dist/NookSill-2.0.1-win64.exe`，
sha256 `2d1e2a1f3b63994c1d3bd34a3cbd10c791ccd1719192a48e8fc54a64177c6e59`。
真机九档尺寸需重启 Dock 后复核。

## ADR-159 修复 Dock 启动崩溃

**决定**

`EnumProcessModules` 的缓冲区长度改用 `capacity * size_of::<HMODULE>()`，
不再传 `size_of_val(&modules)`（那是 `Vec` 结构大小）。用 `module_buffer_len`
封装并由单测锁住单位。ADR-154 引入的动态枚举实现由本 ADR 修正。

**依据**

用户反馈 Dock 打不开。复现得到 `SIGSEGV`，Windows 事件 1000 指向
`nooksill-menu-hook-2.0.1.dll` 的 `0xc0000005`。临时跟踪显示崩溃前
`enum size 704` / `patch 88 modules`，但只走到 `patch module 3`；模块 4 的
基址是 `0x0`。根因是第二次 `EnumProcessModules` 只拿到 24 字节缓冲，
仅写入 3 个 HMODULE，剩余 85 个保持默认空值，随后
`patch_module_imports(NULL)` 解引用 `MZ` 头崩溃。

**代价**

- 无功能代价；临时跟踪代码已删除，不留调试开关。
- 该崩溃在重启使用 ADR-154 之后 DLL 的应用时才触发，升级后必须重启 Dock。

**验证**

`module_buffer_uses_element_size` 锁住字节长度；`build gate` 通过；
`./scripts/package.sh --release` 产出 `dist/NookSill-2.0.1-win64.exe`，
sha256 `d1a445f2d2b7252582ab7dc8dddca05fe1ef56044217aecc87f3449a21a37dae`。
实机启动 8 秒未被超时以外的信号终止（exit 124），近 10 分钟无新的 Dock
Application Error 事件。

## ADR-160 任务栏程序按钮作为托盘面板独立类别

**决定**

托盘面板新增「任务栏程序」区块，数据来自只读 UI Automation：任务栏
`Button` 后代中 `AutomationId` 非空且 `ClassName` 为空的元素，按
`AutomationId` 去重，只取显示名。不截图、不展开溢出、不调用 UIA 的
Invoke，也不复用 `TrayUiIcon`。该区块默认列表，可在设置里改为网格
（`TrayAppsLayout=0/1`）；`Shell_NotifyIcon` 图标区仍走 Hook 缓存和原九档网格。

**依据**

用户要求把任务栏程序按钮也纳入应用，但必须与托盘图标区分。实测 UIA 属性：
Edge / 微信 / WorkBuddy / Nagram / WSL 的 `AutomationId` 是 AppUserModelID
且 `ClassName` 为空；系统按钮有 `SIBTrayButton` 等 class，通知图标的
`AutomationId` 为空。Microsoft 的 AppUserModelID 与 Button Control Type 文档
确认这些属性是任务栏分组与按钮标签的公开来源。本 ADR 限定 ADR-149/152
「不使用 UIA」的范围为 Shell 通知图标数据源；ADR-155 否决的自动化字段识别
仅指系统托盘图标过滤，不适用于此新类别的正向识别。

**代价**

- UIA 只读枚举依赖 explorer.exe 的任务栏可用性；失败时该区块为空，不影响
  托盘图标。
- 只有名称和去重 ID，没有图标像素与点击动作；列表项当前不可点击。
- 最多显示 12 个（列表）/ 16 个（网格），超出在标题显示 `+N`。
- 重新引入只读 UIA，但明确不恢复截图、flyout 展开、点击注入与事件订阅。

**验证**

新增 AppUserModelID 分类、标签裁剪、配置默认值、两种布局尺寸与选项 i18n
单测；`build gate` 通过，`release package` 通过，产物 sha256
`6a1478ae508d38a6139ef73c7fd894fe288d573a562c86474fbaa924158c42ec`。
实机启动 8 秒未崩溃；列表/网格视觉与点击行为需用户复核。

## ADR-161 托盘统一列表 / 网格与程序按钮交互

**决定**

取消 ADR-160 的独立「任务栏程序」区块。`Shell_NotifyIcon` 图标与任务栏
程序按钮进入同一个序列：图标在前，程序按钮在后；`TrayAppsLayout=0`
为统一列表，`=1` 为统一网格，两者最多显示 16 项，超出显示 `+N`。
每一项都有图标、可左键激活、可右键菜单。程序按钮左键聚焦窗口，右键
菜单提供「聚焦窗口 / 关闭窗口」；图标仍走原有回调与托盘菜单。

**依据**

用户明确要求「两者共用列表 / 网格风格，不再分开显示，可自由设置」，并指出
设置项难找。独立区块既不符合心智模型，也让设置位置不直观。清单与网格
共用一套 `visible_items/item_columns/item_rows/item_cell_h`，绘制与命中
由同一次循环产生，避免 ADR-155/158 反复强调的尺寸/命中错位。

程序按钮图标从只读 UIA 的 `ProcessId` 出发，经 `exe_of_pid` 解析 EXE，
再用 `shell_icon` 取图标。不恢复任务栏抓屏、flyout 展开、UIA Invoke 或
`SendInput`。窗口动作使用 `window_for_pid` 找到的可见顶层 HWND，调用现有
`activate_window` / `close_window`。本 ADR 取代 ADR-160 中「分区显示、
无图标、不可点击、上限 12/16」的条款；设置项从 外观移到 行为 › 其它。

**代价**

- 列表最多 16 项，网格九档最多 16 项；超过必须靠 `+N`，没有滚动。
- 程序按钮无可见顶层窗口（`hwnd=0`）时，点击只是隐藏面板，不报错。
- 多窗口应用只取 Z 序第一个可见窗口，不提供窗口选择器。
- 同一 EXE 聚合的程序按钮与托盘图标可能重复显示，这是两类来源的正常结果。

**验证**

`shared_layout_metrics` 覆盖统一尺寸，平台单测覆盖 AppUserModelID 分类与
标签裁剪，i18n 注册/排序测试覆盖新增文案；`build gate` 通过，
`release package` 通过，产物 sha256
`55e982ac94aa20c1682228f51878d7795d6fa201f4d44b5ff6b583a2f8bf7d74`。
实机启动 8 秒未崩溃；图标、点击、右键菜单与设置入口需用户复核。

## ADR-162 修正程序按钮归属并开放原生菜单

**决定**

任务栏程序按钮不再使用 UIA `ProcessId` / `NativeWindowHandle` 作为应用归属。
改为遍历可见顶层窗口，依次用显式 `AppUserModelID`（`SHGetPropertyStoreForWindow`
+ `PKEY_AppUserModel_ID`）、按钮 aid 中的 EXE 路径、窗口标题匹配应用按钮标签，
取匹配窗口的 HWND 与 PID，再从该 PID 的 EXE 提取图标。

程序按钮右键菜单增加「原生菜单」：保存 UIA 按钮矩形，隐藏面板后用真实右键
点击该矩形中心，打开应用自己的跳转列表/系统菜单。ADR-160 中「不恢复
SendInput」的限制仅对托盘通知图标保持；本 ADR 为程序按钮原生菜单开例外，
仍不恢复截图、flyout 展开或 UIA Invoke。

**依据**

用户反馈图标全是资源管理器图标，且部分程序按钮自带菜单。探针实测：
UIA 按钮的 `ProcessId` 与 `NativeWindowHandle` 对 WorkBuddy / 微信均返回
explorer.exe 与同一 Shell 窗口，直接取 EXE 必然得到资源管理器图标。
显式 AppUserModelID 在这些窗口上多为空，但窗口标题分别与按钮标签
`WorkBuddy` / `微信` 一致；修正后探针得到
`E:\Program Files\WorkBuddy\WorkBuddy.exe` 和 `E:\Tencent\Weixin\Weixin.exe`
及其 32px 图标。原生菜单没有公开的 UIA 调用入口，真实右键是用户请求的
唯一可达成路径。

**代价**

- 以窗口标题回退可能在多窗口或标题动态变化时误匹配；只取第一个可见顶层窗口。
- 真实右键会移动鼠标指针到任务栏按钮，不自动还原。
- 新增 workspace windows feature：`Win32_Storage_EnhancedStorage`、
  `Win32_UI_Shell_PropertiesSystem`。

**验证**

平台单测覆盖标题匹配、矩形解析与分类；探针确认 WorkBuddy / 微信的 PID、
EXE 与图标不再来自 explorer；`build gate` 通过，`release package` 通过，
产物 sha256 `fcf38060a1b6df341fc3b696b0f62261ad7b9cacf683f22cff67d618b1440579`。
原生菜单弹出需真机复核。

## ADR-163 原生菜单定位与矩形分隔符修正

**决定**

修复 UIA 按钮矩形按逗号解析的错误：实际格式是 `left; top; width; height`，
因此旧实现得到全零矩形并直接放弃打开原生菜单。解析器同时接受分号与逗号。

原生菜单改为优先向 `Shell_TrayWnd` 的 `MSTaskListWClass` 投递
`WM_CONTEXTMENU`，`lParam` 取「按钮矩形内距用户光标最近的点」；
200ms 内未出现 `SIBJumpView` 才回退到真实右键。不再无条件把光标跳到按钮
中心。

**依据**

用户反馈原生菜单打不开且位置不在光标附近。探针实测 UIA 矩形返回
`815; 0; 38; 38`，分号分隔；旧逗号解析必然失败。向 `MSTaskListWClass`
投递 `WM_CONTEXTMENU` 时：坐标落在按钮内得到 `SIBJumpView` 应用菜单，
坐标落在按钮外得到任务栏背景菜单，说明 Explorer 用 `lParam` 同时决定按钮
身份和菜单位置。`SIBJumpView` 的 UIA `IsTransformPatternAvailable=0`，
无法事后移动到任意坐标；因此只能取按钮内离光标最近的点。

**代价**

- 菜单位置仍由 Explorer 决定，不能真正放到光标处；只在按钮范围内贴近光标。
- 新增 200ms 等待与 `SIBJumpView` 轮询；失败才回退真实右键。
- 回退路径仍会移动光标。

**验证**

新增矩形分号与最近点单测；探针确认按钮内坐标生成 `SIBJumpView`，按钮外坐标
生成任务栏背景菜单；`build gate` 通过，`release package` 通过，产物 sha256
`45cea3a162bacca984ca53b02e16e58f360b9853baca38a39075822c440f5520`。

## ADR-164 程序按钮使用系统托盘原生菜单

**决定**

程序按钮右键菜单中的「原生菜单」改为打开该应用对应的
`Shell_NotifyIcon` 系统托盘图标菜单，调用现有
`tray_ui::action::context_menu`。匹配顺序：程序按钮窗口 PID，其次 EXE 路径
（忽略大小写）。找不到托盘图标时不显示「原生菜单」项。

删除 ADR-162/163 的任务栏跳转列表实现：`show_native_menu`、
`WM_CONTEXTMENU` 投递、真实右键回退、按钮矩形字段和相关 UIA 矩形解析全部移除。
ADR-162/163 中被本 ADR 覆盖的仅是针对任务栏应用按钮原生菜单的部分；
图标归属修正仍有效。

**依据**

用户澄清要的是「程序按钮系统托盘的右键菜单」，不是任务栏按钮自己的跳转列表。
托盘图标菜单已由 Hook 缓存与 `action::context_menu` 支持，来源与托盘面板一致；
任务栏跳转列表属于 Explorer，与用户意图不同。

**代价**

- 只有注册了 Shell 通知图标的应用才有「原生菜单」项。
- PID / EXE 匹配失败时不提供该项，不再回退到任务栏跳转列表。

**验证**

新增 `taskbar_menu_finds_the_apps_tray_icon` 覆盖 PID 与 EXE 两种匹配；
平台分类测试通过；`build gate` 通过，`release package` 通过，产物 sha256
`980f7a6075eb2bec0ea4a9b4682a4c7e62c5610da70dd43986f4a1c8c3e43b10`。

## ADR-165 用 UIA 补足已有托盘图标

**决定**

`tray_ui::enumerate()` 合并 Hook 快照与只读 UIA 发现。UIA 读取通知区按钮，
必要时点击「显示隐藏的图标」展开溢出区，读取后恢复原展开状态。
去重按标签；Hook 项优先。

UIA 按钮的 `ProcessId` 是 explorer.exe，不作为应用进程使用。先按工具提示
匹配可见顶层窗口标题，取该窗口 PID/EXE 与图标；匹配不到时保留标签与矩形，
图标留空显示占位，不再错误使用 Explorer 图标。没有回调数据的 UIA 图标，
`action::activate` / `action::context_menu` 回退为对按钮矩形真实左键 / 右键。

程序按钮匹配托盘图标增加标签规则：应用按钮标签与托盘标签相等或为其前缀时
视为同一应用，覆盖 UIA 项没有 PID/EXE 的情况。

**依据**

用户反馈托盘数量比实际少。探针实测 Hook 快照 5–6 项、通知区可见应用按钮
5–6 项、展开溢出区后另有 16 项；合并后总数 20。Hook 只能记录注入后发生的
`Shell_NotifyIcon` 注册，之前已注册且未再更新的图标不会进快照。
本 ADR 取代 ADR-149/152 中「不使用 UIA」的范围限制，但不恢复 UIA Invoke、
任务栏截图或 Explorer 内存读取。

**代价**

- 枚举会短暂点击溢出箭头；若用户已展开溢出区则保持原状。
- UIA 图标没有回调 ID，真实点击依赖按钮矩形，位置变化后需刷新。
- 工具提示匹配不到窗口时只有占位图标。
- 标签匹配可能把同名应用误关联，优先级低于 PID/EXE。

**验证**

UIA 矩形、标签匹配、Shell 进程排除与程序按钮托盘图标匹配单测通过；探针确认
合并后 20 项；`build gate` 通过，`release package` 通过，产物 sha256
`28fec878575e8b22da303905031237fcfa6baab233c4451f7c979af5a969fc01`。

## ADR-166 列表自适应宽度与微信托盘扩展

**决定**

列表模式宽度由最长标签估算：ASCII 按 6.2px、CJK 按 11px，加图标与内边距，
限制在 220..560px。网格宽度不变。去掉面板标题「System tray」与底部
「Left click to wake, right click for more」提示；仅在截断时显示 `+N`，
同时压缩头尾留白。

微信托盘图标（标签「微信」或 EXE `Weixin.exe`）的右键菜单增加
「显示微信窗口」和「微信截图」。前者聚焦标签匹配的任务栏应用窗口；
后者发送默认截图快捷键 Alt+A。

**依据**

用户要求列表宽度自适应，并去掉固定文案。微信自身托盘菜单实测只有
「退出微信」，因此需要补充常用操作；公开资料确认微信电脑版默认截图快捷键
为 Alt+A，且该快捷键可在微信设置中修改。

**代价**

- 标签宽度是估算值，不是字体测量；极端字体缩放下可能留有少量空白。
- Alt+A 按默认快捷键发送；用户改过微信快捷键时截图项失效。
- 微信窗口按标签匹配任务栏应用，未运行时「显示微信窗口」无动作。

**验证**

列表宽度、微信图标识别与窗口匹配单测通过；i18n 排序/注册测试通过；
`build gate` 与 `release package` 通过，产物 sha256
`cf5e85225f2b73d442a29e5b94814ba7661c9863863db1f36f9ab6140b0d004a`。

## ADR-167 补齐隐藏托盘图标来源并抑制溢出区误触

**决定**

UIA 托盘图标按以下顺序取 PID/EXE/图标：任务栏应用按钮（按标签）、
可见顶层窗口标题、Toolhelp 进程名（按归一化标签）、最后占位。
不再把 explorer.exe 当作应用图标来源。去重按工具提示首行，去掉
`Icon_ToolTip` 辅助窗口。

溢出区展开增加 1.5 秒节流与结果缓存：节流期内直接复用上次发现结果，
不再点击「显示隐藏的图标」；用户已展开时只读不关闭。这样一次展开只产生
一次真实点击，避免面板刷新连锁触发溢出区反复开合。

**依据**

上一版隐藏图标多数只有标签、没有 EXE/图标；探针显示补齐后多数应用能解析
到真实 EXE 与 32px 图标，总数 19。用户还反馈点击展开时溢出区会莫名开合；
点击箭头会触发刷新，刷新又点击箭头，形成链路。节流和缓存切断该链路。

**代价**

- 进程名匹配依赖归一化标签，中文名需要别名（已为微信加 `weixin` / `wechat`）。
- 节流期内新增/退出的托盘图标最多延迟 1.5 秒反映。
- 缓存保存矩形，任务栏布局刚变化时可能短暂错位。

**验证**

进程名匹配、工具提示去重、Shell 排除与平台单测通过；探针确认隐藏图标多数
解析到真实 EXE；`build gate` 与 `release package` 通过，产物 sha256
`8d551119132e4672393f4938b3784e53829f305348c2ab379c461488dbd88df6`。

## ADR-168 列表宽度按显示文本自适应

**决定**

列表模式只绘制工具提示首行，宽度按同一首行估算，不再把 22 字后的内容
截断却仍按全文加宽。宽度上限从 560px 提到 720px，网格模式不变。

**依据**

上一版宽度用完整标签、绘制却走 `wrap_label` 的 22 字截断，出现「面板很宽但
文本仍截断」和状态行撑宽面板两种不一致。egui 支持 `Painter::layout_no_wrap`
精确测宽，但面板尺寸在创建/数据更新阶段计算，当时没有可用 painter；
仍采用 ASCII/CJK 近似，但保证测量与绘制使用同一文本。

**代价**

- 近似宽度受字体缩放影响，极长标签可能仍有少量空白。
- 超长标签被限制在 720px，不再无限扩宽。

**验证**

新增首行一致性与宽度单测；`build gate` 与 `release package` 通过，产物 sha256
`5e35d5c1c9bebba3c2b6481c961600a714a846842bf97b0290956d6812d0af4d`。

## ADR-169 纯代码托盘刷新，禁止模拟展开

**决定**

移除所有对任务栏「显示隐藏的图标」箭头的 UIA 读取与鼠标点击。UIA 只读可见
通知区按钮，不打开溢出区、不移动光标、不注入鼠标事件。ADR-165/167 中
「点击 chevron 展开溢出区」「节流/缓存展开结果」的条款作废。

新增 `tray_ui::refresh()`：进程内一次，向所有顶层窗口广播注册的
`TaskbarCreated` 消息（`SendMessageTimeoutW`, `SMTO_ABORTIFHUNG`, 1000ms），
请求应用重新添加通知图标；Hook 捕获随后发生的 `NIM_ADD`。托盘枚举前调用
该刷新。探针 `examples/tray_hook_probe.rs` 输出 Hook、任务栏应用、UIA、合并
来源与图标覆盖，支持 `--no-uia`。

**依据**

用户明确要求不打开或选中系统自带的「显示隐藏的图标」，完全由代码层实现。
公开资料确认 `TaskbarCreated` 是 Shell 通知应用重建托盘图标的标准消息；
UIA 无法枚举未显示为 UI 的溢出图标，模拟点击属于行为层方案，予以撤销。

**代价**

- 没有处理 `TaskbarCreated` 的应用，其隐藏图标仍不会出现在 Hook 快照。
- 广播只执行一次；后续启动的应用仍由 Hook 正常捕获。
- 托盘面板总数会少于模拟展开方案，但不再干扰系统任务栏。

**验证**

平台与 UIA 测试通过；探针实测 Hook 5 项、UIA 可见 4 项、合并 8 项，
未再展开溢出区；`build gate` 与 `release package` 通过，产物 sha256
`036acb35e8b69a6b67b6a9dd3778c4372962ac84200e993804b2a67b1ad9854b`。

## ADR-170 通用化系统托盘图标过滤

**决定**

不再用本机语言/设备相关的标签表判断系统图标。系统图标只按 Shell 进程判定：
EXE 文件名为 `explorer.exe` 或 `ShellExperienceHost.exe` 的注册项被过滤。

UIA 可见按钮必须能解析到非 Shell 的 EXE 才进入面板；解析不到的按钮视为
Shell 状态控件并丢弃。TaskbarCreated 广播与 Hook 流程不变。

**依据**

上一版用「扬声器 / 电池状态 / 蓝牙设备」等标签过滤，依赖本机语言与设备，
不符合通用要求。实测这些系统控件与应用按钮在 UIA 的 ClassName、
AutomationId、FrameworkId、HelpText、LegacyIAccessible Role/State 上完全一致，
无法用结构属性可靠区分；但系统控件没有可解析的应用 EXE，应用图标可经
Hook、任务栏应用、窗口标题或 Toolhelp 进程名解析到 EXE。

**代价**

- 完全无法解析到 EXE 的第三方应用图标会被丢弃，宁缺勿误。
- 受保护进程若连进程名都匹配不到，也会缺失。

**验证**

Shell 进程判定、标签不影响判定、平台托盘测试通过；探针实测 Hook 5 项、
UIA 0 项、合并 5 项，系统状态控件不再进入面板；`build gate` 与
`release package` 通过，产物 sha256
`98c6cc0a459b77ecb5516ba4dbd932f86d69a6d43218a5d0dbe9880da179bffd`。

## ADR-171 参考上游的注册表托盘发现

**决定**

托盘应用来源改为 Hook 快照 + `HKCU\Control Panel\NotifyIconSettings`：
注册表的每项解析 `ExecutablePath` / `InitialTooltip`，展开环境变量与
KnownFolder GUID，跳过 Shell/系统 EXE 与自身，按 EXE 文件名去重，只保留
正在运行且拥有真实主窗口的程序。图标取 EXE 的 32px Shell 图标。

Hook 项优先；注册表补充 Hook 启动时已存在的图标。左键对注册表项回退为
按 EXE 查找并置前其主窗口。探针输出 Hook / Registry / 合并来源，支持
`--no-registry`。不再依赖 UIA 可见按钮补足应用图标。

**依据**

上游 `wang01116/MiniDock` v2.8.5 的 `minidock.c` 使用
`NotifyIconSettings` 作为 Windows 11 22H2+ 的托盘来源，因为任务栏工具栏
已不可读；并用「有真实主窗口」过滤后台服务。参考思路后，本实现用代码层
数据源替代任何任务栏 UI 展开/点击，同时保留本项目的 Hook 与右键菜单链路。

**代价**

- 没有真实主窗口的纯托盘程序会被过滤。
- 注册表保存的是历史注册，按 EXE 去重后同程序多个图标只保留一个。
- 注册表项的回调 HWND/ID 未知，左键按窗口置前；原生右键菜单仍依赖
  Hook 项或程序按钮匹配。

**验证**

进程/窗口过滤、EXE 去重、Shell 排除与托盘测试通过；探针实测 Hook 5 项、
Registry 2 项新增、合并 7 项且全部有 EXE/图标；`build gate` 与
`release package` 通过，产物 sha256
`35d398f0b3929645cac346e3a3672ae7b93926a4d2457590aad66bb0d3bcbdd7`。

## ADR-172 三级去重与固定左键顺序

**决定**

托盘去重按三级：完整 EXE 路径 → AppUserModelID → EXE basename。Hook 项在
存在 owner HWND 时读取窗口 AppUserModelID；注册表项从匹配到的主窗口读取。
Hook 的 owner/callback 身份仍优先。

左键固定顺序：主窗口置前（任务栏应用快照，其次按标签/EXE 匹配）→
Hook 回调消息 → 注册表 EXE 查找窗口并置前。任何路径都不启动新实例。

**依据**

用户要求去重更严谨，并固定左键顺序。上游 v2.8.5 也明确「有窗口就置前，
没有窗口就点真实托盘图标」，且不再启动程序；本实现避免 UI 点击，故用
Hook 回调替代真实点击。

**代价**

- 注册表项没有 Hook callback，左键只能置前窗口，不能保证唤醒纯托盘状态。
- AUMID 仅窗口显式设置时可取得；多数程序仍靠路径或 basename 去重。
- basename 去重会合并同名 EXE 的多实例，与上游「一个程序一个图标」一致。

**验证**

EXE 路径、AUMID、basename 去重单测通过；托盘测试与门禁通过；`release package`
通过，产物 sha256
`10a0b4841ee5ff6b6df5a0911a2b25409830026960265048c9bde02b55b8da35`。

## ADR-173 同步上游原生右键菜单与固定 Hook 产物槽位

**决定**

右键菜单按上游 v2.8.5 链路补齐：先发 Hook 回调；无回调时按托盘标签/EXE
名用 UIA 找到任务栏按钮并右键点击；再回退到 `Shell_NotifyIconGetRect`
定位图标后右键。点击期间临时隐藏系统光标，右键菜单保留在托盘位置。
不展开隐藏区。

打包脚本只保留两个固定 Hook DLL 槽位：`nooksill-menu-hook-<ver>.dll`
和 `.next.dll`。固定名被占用时才写 `.next`；覆盖失败时不再生成时间戳 DLL。
打包前清理其余历史 Hook DLL。

**依据**

WorkBuddy 上游能对注册表发现的托盘项打开应用自带菜单，因为其对真实任务栏
按钮做右键；当前方案只发 Hook 回调，注册表项无 callback，因此菜单不弹出。
上游链路可同步，但隐藏区展开继续禁止。时间戳 DLL 每次打包新增文件，
占用 dist 且需要人工清理。

**代价**

- 原生右键依赖任务栏可见且托盘按钮名称能匹配到标签或 EXE 文件名。
- 真实右键会短暂把光标移到托盘图标；已隐藏光标减轻视觉跳动。
- Hook DLL 被进程锁定时只能更新 `.next` 槽位，下次重启才生效。

**验证**

全量清理 `target/` 与 `dist/` 后单次门禁通过：340 + 298 + 14 + 3 + 160 + 7 +
31 + 63 + 2 + 3 项测试全通过；单次 release 打包通过，dist 仅 3 个文件；
产物 sha256
`8c3d251649c7a998e06472c6fb2eb4ecc8381edd7a14603da5ef24ade3c39955`。

## ADR-174 menu-hook 安全探针

**决定**

Hook DLL 导出 `probe()` 与 `status()`。`probe()` 返回固定 ABI 的
magic/version/caps；Dock 注入前先做文件与加载双重检查：

- 文件必须是 64 位 PE DLL，大小 0..64 MiB，PE32+ 头有效。
- 加载后必须导出 `probe`，magic `0x4E4F4F4B`、version 1、caps 含 menu+notify。
  - 任一检查失败即释放模块、打印理由并拒绝注入。
- 新增 `menu_hook_probe` 示例与 `NOOKSILL_HOOK_DIR` 覆盖目录，便于单独验 DLL。

**依据**

全局 hook 会映射进所有 GUI 进程，装错架构或错版本 DLL 影响面大。
安全要求是快速失败、只加载已知目录、先静态验 PE 再动态验导出 ABI。

**代价**

- ABI 新增字段必须递增 version，Dock 与 DLL 需同步构建。
- 探针会短暂加载 DLL，但安装前释放，不注册 hook。
- 未做代码签名校验；只保证本仓库产物与 ABI，不防同目录恶意替换。

**验证**

门禁通过；`NOOKSILL_HOOK_DIR=dist cargo run -p nooksill-gpu --example menu_hook_probe`
实测 `ok=true`、`machine=0x8664`、`magic=0x4E4F4F4B`、`version=1`、
`caps=0x3`；release 打包 dist 仍 3 文件；产物 sha256
`33103bd17f1bae328a067445264767562aef4ccef290beedb321b67716dce456`。

## ADR-175 安全探针二次加固

**决定**

探针增加三项：DLL 文件名前缀与符号链接检查；PE 节区禁止 `W+X`；报告
DLL 自身 SHA-256。PE 解析用边界安全读取，不再依赖切片 panic。新增
`parse_pe` 正负测试。

**依据**

全局 hook 会进入所有 GUI 进程。仅验 magic/version 不足；错误架构、
被替换的符号链接与可执行可写节都不应被加载。

**代价**

- 只检查最终文件是否为符号链接，不检查父目录或硬链接。
- 未做代码签名校验；SHA-256 只用于诊断，未与硬编码值比对。
- 合法带 `W+X` 节的 DLL 会被拒绝；本项目 Hook DLL 不含此类节。

**验证**

`parse_pe` 正负测试、门禁与 release 通过；探针实测输出 `sha256=
f56893e8edfd55f71e26843e9d2582ce26a9b8c9b044614fc8de6ed5660e0a98`；
打包后产物 sha256
`d655ff29e7f362c7c7a18e91116974280ff0e0388f3bc4e794ea6430c9a812bc`。

## ADR-176 Windows 10/11 托盘工具栏回退

**决定**

托盘发现顺序改为 Hook → Explorer 通知工具栏 → 注册表：

- 工具栏来源读取 `TrayNotifyWnd/SysPager/ToolbarWindow32` 与
  `NotifyIconOverflowWindow/ToolbarWindow32`，用 `TB_GETBUTTON` /
  `ReadProcessMemory` 取 owner、uID、回调消息、tooltip 与屏幕矩形。
- 只保留 owner 仍存在、EXE 可解析、非 Shell 的项；按 owner+uID 去重。
- 工具栏为空或读取失败时才走 `NotifyIconSettings` 注册表。

探针默认按同一顺序选择来源，`--legacy` / `--registry` / `--no-registry`
可单独验证。

**依据**

Windows 10 与较早 Windows 11 的隐藏托盘图标保存在 Explorer 的
ToolbarWindow32 控件，注册表没有记录；当前机器实测工具栏能读出 12 项，
比注册表 2 项完整。上游 v2.8.5 同样优先读工具栏，注册表仅作新版回退。

**代价**

- 工具栏读取依赖 Explorer 进程与 64 位布局；32 位 Explorer 不支持。
- 需要 `PROCESS_VM_READ` 权限；受保护进程或无权限时自动退回注册表。
- 工具栏矩形可能是旧的隐藏位置，仅用作右键定位候选。

**验证**

门禁与 release 通过；`tray_hook_probe` 实测默认走 Legacy 并读到 12 项，
全部有 EXE/图标；`--registry` 仍可读注册表。产物 sha256
`31a5ee0f8f7cc7fa74a6ef60169f80be3f629cd8b98160e455ef86c2b3aee74b`。

## ADR-177 发布版内置 menu-hook 探针

**决定**

发布版 `NookSill.exe` 增加 `--menu-hook-probe`：附加父控制台，输出 DLL
路径、检查结果、PE 架构、SHA-256、已安装状态、magic/version/caps；失败
返回退出码 1，不创建 Dock 窗口。开发示例 `menu_hook_probe` 保留。

**依据**

安全探针此前只在开发示例里，用户拿到 dist 后无法直接验证 Hook DLL。
内置参数让发布产物可现场自检，且不改变正常启动路径。

**代价**

GUI 子系统下附控制台失败时仍返回退出码，终端不可见；不影响正常启动。

**验证**

发布版 `NookSill-2.0.1-win64.exe --menu-hook-probe` 实测 `ok=true`、
`machine=0x8664`、`magic=0x4E4F4F4B`、`version=1`、`caps=0x3`；门禁与
release 通过，产物 sha256
`26e36f962f5e7701bd4105a12b8f765352b048c2a598ef33825bc6e4611f7f37`。

## ADR-178 可移植 EXE zip 发布与更新

**决定**

正式版与 Beta 都发布可直接解压运行的 zip，不再把裸 exe 作为 Release 资产：

- zip 根目录：`NookSill.exe`、`nooksill-menu-hook-<ver>.dll`、`LICENSE`、
  `README.md`。
- 资产名：正式 `NookSill-<ver>-win64.zip`；Beta
  `NookSill-<ver>-win64-debug.zip`；各自附 `.zip.sha256`。
- CI 在打包后解压 zip，确认 `NookSill.exe` 存在并运行
  `--menu-hook-probe`；GitHub Release 只上传 zip、zip 校验和与 Setup.exe。
- 更新器优先选择 `NookSill-*.zip`，旧 release 的裸 exe 继续兼容。下载先按
  zip 的 digest/大小校验，再解压到 exe 同目录；marker 同时记录 exe 与 hook
  的哈希，安装脚本只替换 exe，hook 在解压阶段落位（同名占用时加 `-2`）。

**依据**

用户要求 Beta/正式版统一为 FluentSetup 风格的可移植 EXE 压缩包；更新
必须能处理 zip，否则新 Release 无法被旧更新器安装。

**代价**

- zip 下载体积比裸 exe 略大；更新进度按 zip 大小显示。
- 解压后新 hook 先落在运行目录，旧 hook 仍保留到进程退出。
- 旧版本更新器只认 `.exe`，需要先手动更新到本版本后才能走 zip 链路。

**验证**

门禁通过；`package.sh --release` 生成 zip，解压内容为 4 个文件，运行
`NookSill.exe --menu-hook-probe` 得到 `ok=true`；更新器 24 项测试与 zip
解压单测通过；产物 sha256
`9779cd30a60d6c72ec55ae19d317374c6ff39958fb36e95c0650f75db1a11b54`。

## ADR-179 本地 WSL CI 与 Setup.exe

**决定**

新增 `scripts/ci-local-wsl.sh` 与 `scripts/verify-portable-zip.py`，在 WSL
中调用 Windows `cargo.exe`，复用 CI 的源门禁、fmt、资产规则和 zip 探针：

- 默认快速模式：文本门禁、fmt、workflow 资产规则、现有 zip 解压 + 探针。
- `--full` 追加 clippy 与 workspace 测试。
- `--channel release|beta` 选择要验的 zip；正式通道要求
  `dist/setup/*.exe` 存在，设置 `FSETUP` 时再跑 `fsetup inspect`。
- CI 的 zip 验证也改为调用同一 Python 校验器，避免两套逻辑。

安装器按 THRM 的 FluentSetup 流程：`installer/bin` 放裸 exe 与 hook DLL，
`fluentsetup.json` 的 source 相对 installer 目录，输出到 `dist/setup`。
Workflow 的 `stage installer source` 同时复制两者。

**依据**

用户要求本地用 WSL 快速模拟 GitHub workflow，并参考 THRM 构建 installer。
WSL 直接跑 Linux cargo 会得到不同目标；调用 Windows cargo.exe 才与 CI 一致。
安装器缺少 hook DLL 时首次安装没有原生菜单，因此必须一起打包。

**代价**

- WSL 脚本不重新编译，只读现有 dist；代码改动后仍要 Windows package。
- WSL 路径必须在 `/mnt/<drive>/...`，Linux `/tmp` 下的 exe 不能被 Windows 启动。
- Setup.exe 未签名；正式签名仍需 Certum secrets 与 `--sign`。

**验证**

WSL 快速模式通过：源门禁、fmt、workflow 规则、zip 4 文件、探针
`ok=true`、安装器存在；`fsetup inspect` 显示 `NookSill 2.0.1`、payload 3
文件、`OK`。安装器 sha256
`11d3f080aca4e581a411ba198e8d856d78f29015aa850f1dbc6df94107bfd187`。

## ADR-180 托盘列表行数上限与滚动条

**决定**

新增 `TrayListRows`（`[widgets]`，默认 16，0..32），列表模式按它限制一屏
行数：0 显示全部行，正数超过一屏时显示右侧滚动条。滚轮每次 3 行，滑块
可拖动；滚动范围按 `总行数 - 可见行数` 钳制。网格布局不受影响。

`TrayListRows` 在 行为 › 其它 › 托盘布局 下方以滑条显示，只在列表布局
出现；文案明确「0 = 全部」。面板高度随可见行数变化，滚动时固定窗口尺寸。

**依据**

原实现列表硬上限 16 行，超出只显示 `+N`，无法看到被截断的图标；用户
要求能选择始终显示全部，或限制行数并滚动。

**代价**

- 0 = 全部时行数很多会把面板拉得很高，由用户自行控制。
- 滚动条是自绘的，只支持列表；网格仍用九档和 `+N`。
- 滚动位置在刷新数据/切换布局时回到顶部。

**验证**

门禁通过；列表布局单测覆盖 16 行上限、0 = 全部、滚动钳制和面板高度；
WSL 快速模式通过，zip 探针 `ok=true`；产物 zip sha256
`30dd2ac5fd84f1a59c8309d3ce280f4eae345035b26cae89172921f1c202b035`。

## ADR-181 托盘应用按钮改为窗口枚举

**决定**

托盘面板里的「任务栏程序按钮」不再从 UI Automation 按钮读取，改为枚举
可见、无父窗口、非工具窗口且未 cloaked 的顶层窗口：

- 按 AppUserModelID 或 EXE 路径去重，保留真实 HWND、PID、EXE 与图标。
- 32 位应用与 64 位应用都走同一条路径，不再依赖 UIA 返回 explorer.exe。
- 已在 Shell 通知图标中出现的应用不再追加任务栏窗口副本，优先保留带回调的
  通知图标条目。
- Hook 缓存没有捕获到像素时，用 EXE 的 shell 图标补位。
- 左键顺序保留为「应用窗口 → Hook 回调 → 工具栏矩形真实点击 → 激活已有
  窗口」，任何分支都不启动新进程。
- 安装器只复制一个最新 hook DLL；工作流先清理旧槽位再复制。

**依据**

用户反馈一批任务栏程序按钮没有图标、点击无反应、右键菜单打不开，覆盖
QuickLook（x86）、微信、QQ、WorkBuddy、Nagram。UIA 按钮归属 explorer.exe，
新任务栏结构也容易漏项；窗口枚举直接拿到应用自己的 HWND 和进程路径。
检索确认 Explorer 工具栏 `TRAYDATA` 第三字段是 `uCallbackMessage`，现有
legacy 回调读取保持不动。

**代价**

- 窗口枚举是任务栏按钮的近似：没有可见窗口的运行中后台程序不会列出。
- 多窗口应用按 AUMID/EXE 合并，标题只取第一个窗口。
- 仍无法让 64 位全局 Hook 注入 32 位进程；这里只保证图标和已有窗口操作
  可用，32 位 Shell 通知图标的原生菜单依赖 legacy 回调/矩形路径。

**验证**

任务栏探针在真机得到 6 项且全部有真实 EXE 图标；平台 160 项测试、门禁
通过；WSL 快速模式通过，zip 与 zip 内 hook 探针均 `ok=true`；产物 zip
sha256 `b85608264205dee1526e4788aff61084e0e1b393af17ec0f667e02084476a4c7`。

## ADR-182 同步上游 v2.9.0 的 Dock 功能（不含顶栏）

**决定**

按 v2.9.0 发布源码与 v2.8.8 的 diff 同步 Dock 侧功能，顶栏、任务栏透明
注入、启动台材质、自定义小组件与内存/性能调整不在本轮：

- 文件夹条目用 `appmode` 高位存排序 / 升序 / 显示方式，编码与上游
  `FV_SORT` / `FV_ASC` / `FV_VIEW` 一致；右键菜单平铺切换（menu 没有子菜单）。
- 点击文件夹打开 `GroupWindow`：弧形末项是「在资源管理器中打开」箭头；
  网格按 4 列、最多 5 行滚动，`GridOp` / `GridRad` / `GridBlur` 只作用于该面板。
- 悬停 0.2 秒打开由主循环计时，不以定时器常驻；面板打开或拖动时清零。
- `[Misc] RaiseAbove` 与外部 `#32768` 菜单走同一个前台钩子：命中时
  `SetWindowPos(dock, panel)`，恢复时重新置顶。
- 新增 `WidgetKind::Desk` / `Ime`。返回桌面在 `platform::sysact::DesktopToggle`
  里保存被最小化的 HWND；输入法菜单只做屏幕键盘、Win+. 表情面板与
  `WM_INPUTLANGCHANGEREQUEST` 切换。
- `WFillD/WFillL` 只改小组件卡片的前景；`WOpOn/WOp` 与 `WDockGap` 分别覆盖
  条带不透明度与栏体间距。`MenuOp/MenuBlur` 是菜单专属值，磨砂开关仍只有
  `BgMode` 一个。

**依据**

用户要求同步 v2.9.0 Dock 栏相关功能，顶栏除外。逐函数 diff 确认本轮相关的
新增只有 `Grid*` / `FolderViewEff` / `Cw*`（自定义小组件，未做）/ `DrawDeskWidget`
/ `Ime*` / `MenuBlurOp` / `OverlayProc` 与 `WDockGap`；`Cw*`、`LpMat` 与任务栏
注入属于独立子系统，规模大于本轮 Dock 修补，另开一轮。

**代价**

- 文件夹网格是 4 列而非上游 5 列，且最多 5 行后滚动；组面板沿用同一套几何，
  未单独引入 5 列布局。
- 弧形展开没有逐项 260 ms 展开动画，只保留布局与末项箭头；做动画需要每帧
  重绘 11 个槽位，收益低于本轮其他项。
- 自定义小组件、widget group、启动台材质/小启动台、任务栏透明尚未同步。
- `GridFrost` 未建模：磨砂统一由 `BgMode` 管，网格面板的模糊强度只由
  `GridBlur` 缩放。

**验证**

`cargo test -p nooksill-core` 344 项、`-p nooksill-gpu` 300 + 14 项、
`-p nooksill-settings` 63 项全部通过；`cargo clippy --all-targets` 无警告；
`Item` 新增 `appmode` 高位往返测试，`core::folder` 覆盖自然排序、种类优先与
降序。

## ADR-183 输入层补键盘映射与剪贴板桥接

**决定**

- `map_vk` 补齐字母（`0x41..=0x5A` 按索引查表）、`PageUp` / `PageDown` /
  `Insert`。
- 新增 `clipboard` 模块，用 Win32 `CF_UNICODETEXT` 读写系统剪贴板。
- 设置窗与编辑对话框发出 `Event::Copy` / `Event::Cut` / `Event::Paste`：
  Ctrl+C / Ctrl+X / Ctrl+V，外加 Windows 习惯的 Ctrl+Insert、Shift+Insert、
  Shift+Delete（`input::clipboard_action`）。
- 每帧末处理 `OutputCommand::CopyText`，把 egui 里选中的文本写回系统剪贴板：
  复制/剪切不需要自己解析选区，`TextEdit` 已经把结果算好了。
- 性能统计串改为语言中立，不再拼中文单位。

**依据**

- egui 0.37 的集成契约：`TextEdit` 只从 `Event::Copy` / `Event::Cut` /
  `Event::Paste` 与带 command 修饰的 `Key` 事件取剪贴板、全选与撤销；帧末通过
  `OutputCommand::CopyText` 要求集成写剪贴板（docs.rs/egui/0.37/enum.OutputCommand）。
  自己解析选区再写剪贴板，等于把 `TextEdit` 的内部状态抄一遍。
- egui-winit 的既有约定：Ctrl+C / X / V、Windows 的 Ctrl+Insert / Shift+Insert、
  粘贴时 CRLF→LF。沿用这套约定，从记事本、浏览器复制过来的多行文本不会多出
  空行。
- 本仓库此前完全没有剪贴板与字母键映射：`grep -rn "Event::Copy\|copied_text\|OpenClipboard" crates`
  为空，导致所有文本框不能粘贴、Ctrl+K 搜索快捷键是死键 ——
  `settings_win/shell.rs:100` 读 `Key::K`，而 `map_vk` 从来没产生过这个键。

**代价**

- 每个自绘窗口各自翻译按键，三处（设置窗、编辑对话框、dock 内嵌输入）需要
  同步维护；漏一处就是「这个框能粘贴、那个框不能」。
- `OpenClipboard` 可能被其它进程占用，需要重试与静默失败；拿不到剪贴板时不
  提示，也不清空现有内容。
- 只支持纯文本，不支持图片 / 富文本剪贴板；从 Word 复制带格式的文字会退化成
  纯文本。


---

## ADR-184 语义色 token 下沉到 core

**决定**

`nooksill-core::theme` 持有唯一一组语义色 token：`surface` / `ink` / `ink_sub` /
`faint` / `line` / 危险色 / 成功色，按明暗两套解析。`PanelStyle`、右键菜单、
启动台、设置窗壳层、托盘气泡的文字与线条都读这组 token。组件特有的表面与
alpha（玻璃底色、菜单表面、栏体渐变、气泡反色）保留为 component token，允许
局部覆盖，但不再另造一套「主文字 / 危险色」。core 单测用 WCAG 对比公式校验
主文字 ≥ 7:1、次级文字 ≥ 4.5:1。

**依据**

- 前置检索（2026-12-01）：设计令牌通行做法是 primitive → semantic → component
  三层，语义层统一主题切换，组件层只保留局部覆盖；W3C DTCG 也是按 `$value`
  与 `$type` 分层的思路。暗色模式不是把颜色反转，而是按感知亮度重新映射。
- 仓库此前有四套各自为政的调色板：`PanelStyle` / `menu::Colors` / 启动台内联
  / 设置窗 `accent::apply_visuals`。菜单的危险色甚至是另一对数值
  （255,116,116 / 198,40,40），与 `UI_DANGER` 不同源，用户改警示色时菜单不变。
- `nooksill-core` 明确不依赖 Win32/egui，用 `[u8; 3]` 存 primitive 最合适；
  上层各自转成 `Color32`，不引入新依赖。

**代价**

- 菜单危险色改走 `widgets::style::danger()`（读 `UI_DANGER`），深色下比原来的
  亮红略暗。
- 启动台次级文字变化明显：深色由 (200,202,214) 变 (222,226,236)，浅色由
  (90,94,108) 变 (42,43,51)；与其它面板一致，但旧截图会不同。
- component token 仍允许局部覆盖，不能保证所有表面逐像素同值；只保证语义色
  一份来源、对比度有测试兜底。

---

## ADR-185 实时预览滚动折叠

**决定**

设置页的实时预览在向下滚动时上移，只保留底部 1/4 高度并用半透明遮蔽淡化；
任何设置项写回配置后重新展开。向上滚动不触发展开，切页时折叠状态清零。
预览只在外观 / 图标 / 效果 / 附件四页显示；组件页只画小组件条带，不画应用 Dock 栏。

**依据**

用户要求滚动时让预览让出注意力。预览原本固定在滚动区上方，长卡片页会让它长期
占据 158px；改为折叠后可把卡片上移约 110px。折叠方向按「内容上移」实现，
遮蔽用共享 surface token 的半透明层近似模糊——这是纯 egui 草图，没有桌面
捕获纹理，做真高斯模糊要引入额外渲染层，收益不足。展开只认配置写回，避免
滚动到底部时预览反复弹出。

**代价**

- 折叠态只能看到草图底部四条，用户需要改设置才能恢复完整预览；向上滚动
  不会展开，这是刻意选择。
- 半透明遮蔽不是真模糊，只降低对比度，不等同于亚克力效果。
- 组件页预览增加 4 个小组件键的读取；`preview.rs` 与 `pages/mod.rs` 为守住
  600 行门禁拆出 `preview/widgets.rs` 与 `pages/render.rs`。

**验证**

`./scripts/build.sh --gate` 通过（963 tests / 1 ignored）；纯函数
`fold_step` 覆盖动画收敛与零 dt，集成测试覆盖切页 / 展开信号与组件页预览；
离屏截图目检折叠条带与小组件条带未越界。

---

## ADR-186 设置信息架构：附件改组件，效果归效果

**决定**

「行为 → 附件」页改名「组件」，页面标题、侧栏标签、副标题、所有中文文案统一用
「组件」。该页只放组件相关内容：时钟、组件条带开关与顺序、组件弹窗、资源监视器
设置、相关工具、组件外观。图标倒影从组件页移到「外观与质感 → 效果」页，与
环境烟雾同属视觉效果；组件外观卡片从「外观」页移到组件页。旧 i18n 英文键
（`Extras`、`Dock extras`、`Clock, reflection, widgets and browser.`）保留不用。

**依据**

原组件页混了时钟、倒影、组件开关、工具四类内容，外观页又放了一张组件外观卡，
同一个概念分散在两页，搜索和改设置都要来回跳。倒影改的是 Dock 栏的绘制效果，
不是组件；组件外观和组件开关属于同一对象，放在一起才好维护。改动复用已注册
的 `Widgets` 等键并新增 `Clock` / `Reflection` 两个短标题键，不引入新配置键。

**代价**

- 页面改名会让旧文档、截图和肌肉记忆里的「附件」失效；英文键保留但中文值也
  改成「组件」，旧键成为死条目。
- 倒影从组件页首屏消失，找它的用户需要去效果页；这是刻意的归类修正。
- 两个旧键未删除，i18n 表继续增长；删键要与所有语言表同步，本轮不做。

**验证**

`./scripts/build.sh --gate` 通过（967 tests / 1 ignored）；新增
`倒影归效果组件外观归组件` 测试，并改写外观页滑条测试以覆盖迁移后的组件页。
离屏目检组件页与效果页，标题、侧栏和卡片内容一致。

---

## ADR-187 设置搜索覆盖页面内容

**决定**

设置搜索不再只匹配导航标签。构建期由 `build.rs` 扫描各页面源码里的 `t("...")`
字面量，生成「页面 → 文案键」索引；运行期按当前语言同时匹配英文键和译文。
侧栏除匹配的一级/二级导航外，再列一组「搜索结果」行，显示命中文案，点击直达
所属页面并恢复其分组与标签条。分组也因子页内容命中而显示。

**依据**

旧实现只看导航标签，改版后大量控件（倒影、磨砂强度、资源监视器等）根本搜不到。
让构建脚本读源码生成索引，新增一行 `t("...")` 就自动可搜，避免手工维护第二份
会漂移的清单；运行时解析译文，中英文界面都能命中。

**代价**

- 新页面文件必须登记进 `build.rs` 的 `PAGES` 表，否则不会进索引。
- 索引包含提示语和选项值，宽泛词（如「关闭」）会命中很多页。
- 每页只展示第一条命中，不做控件级定位或高亮；点击后落到页面顶部。

**验证**

`./scripts/build.sh --gate` 通过（970 tests / 1 ignored）；纯函数测试验证
非导航文案可命中且每页都有索引，集成测试验证中文搜索「倒影」列出结果行并
跳到效果页。离屏截图确认侧栏结果区无裁切或重叠。

---

## ADR-188 导航列的键盘光标

**决定**

侧栏维护自己的 `nav_cursor: Option<usize>`：↑/↓ 在一级项或分组标签间环绕，
Enter / Space / → 激活光标所在行，← 与 Esc 从分组返回一级。只有方向键激活后
才画强调色描边；鼠标点击和键盘激活都清空光标，避免常驻在无关行上。
开关、按钮、颜色块已支持 Enter / Space，滑杆支持方向键与 Home/End，组合框沿用
egui 原生键盘操作；本次只补导航列。

**依据**

自绘导航行调用 `request_focus` 后，egui 的真实焦点会在多步 harness 帧中漂移，
后绘制的返回行还会把它抢走；聚焦行收到 Enter 时 `Response::clicked()` 也会置位，
把光标拉回旧行。用显式光标并消费原始按键事件，行为与帧数、绘制顺序无关。

**代价**

- 光标是额外 UI 状态，过滤或切页后要 clamp 到现有行数。
- 它不跟 egui 原生 Tab 焦点联动：Tab 仍能到达行，但描边只表示 ↑/↓ 光标。
- 返回按钮不进入光标链，键盘返回靠 ← / Esc。

**验证**

`./scripts/build.sh --gate` 通过（972 tests / 1 ignored）；新增
`方向键与回车可以操作导航`、`分组内方向键切换标签与返回` 两个集成测试。

---

## ADR-189 繁体中文完整化

**决定**

`zh-TW` 从 50 条示例表补齐到与英文键一一对应（884 条），不再有已注册文案
回退英文。表由 zh-CN 文案经 OpenCC `s2twp` 生成，另把「窗口 / 抓屏」改成
台湾惯用的「視窗 / 擷取畫面」，General 从「常規」改为「一般」；与英文 /
简体表一样按英文键字节序拆成 `zh_tw/{first,second}.rs`，在模块里拼接。

顺带：语言选择项的「简体中文」在繁体界面显示为「簡體中文」；实时预览里
写死的 Tray / Tools / IME / Desktop 标签改走 i18n；离屏截图工具支持
`lang=zh-TW` 参数做目检。

**依据**

原表刻意只放常用词，绝大多数设置项在繁体界面显示为英文，不能算完整语言支持。
检索确认 OpenCC 支持简繁、地区变体与惯用语转换；`opencc-fmmseg` 的 `s2twp`
可按词转换，避免逐条人工翻译 884 句。生成后仍保留人工审校的台湾用语覆盖。

**代价**

- 繁体表由简体表派生：简体文案改动后要重新生成，否则出现旧译；本轮未把
  生成器纳入仓库依赖，只在 ADR 记录方法。
- 机器转换不能保证每句都是地道台湾用语；目前只修正了两个已知惯用语。
- 表增长到 884 条，必须拆两段才守得住 600 行门禁。

**验证**

`./scripts/build.sh --gate` 通过（971 tests / 1 ignored）；新增
`traditional_chinese_covers_every_registered_key` 保证键全覆盖，原排序、
占位符、回退测试继续通过。离屏截图目检繁体侧栏 / 卡片 / 预览卡片无简体字、
无英文残留、无裁切。

---

## ADR-190 设置文案常驻不可选中

**决定**

导出 `disable_label_selection(ctx)`，在窗口 shell 画品牌 / 状态文字之前，
以及每次 `settings_ui` 入口，无条件把亮暗两套 style 的
`selectable_labels` 与 `multi_widget_text_select` 设为 false。`TextEdit`
保留自己的选择，搜索框、快捷键、HEX 输入仍可编辑。

**依据**

旧代码只在 `settings_ui` 里判断当前 style 为 true 时才关选择，而且执行时机
在 shell 的品牌和状态文字之后；`set_theme` 会把 style 恢复默认。结果就是
主题切换帧或顶栏文字仍能被拖选。无条件设置并提前到 shell 入口，覆盖这两处。

**代价**

- 每帧调用一次 `all_styles_mut`，作用于该 `Context` 的全部覆盖层；设置窗口
  里没有需要选中标签的场景，这是有意的。
- `TextEdit` 不受此开关影响：如果用户想连输入框一起禁选，需要另做改动，
  但那会破坏编辑。

**验证**

`./scripts/build.sh --gate` 通过（972 tests / 1 ignored）；新增
`主题切换后文案仍不可选中`，切换亮色主题后检查亮暗两套 style 都保持关闭。

---

## ADR-191 导航与内容区的层级收尾

**决定**

- 卡片渲染时若 `note` 与当前页副标题相同就不画：副标题只属于页头。
- 页头副标题 11 → 12 px，卡片标题 13.5 → 14.5 px，搜索结果分组标题
  11 → 12 px；控件标签保持不变。

**依据**

离屏目检发现效果页首卡的说明与页头副标题逐字重复，白白占一行并把开关推到
折叠线以下；同时页头副标题偏小，卡片标题与控件标签区分度不足。统一层级后
首屏能看到更多实际设置，搜索结果分组也不再像草草附上的小字。

**代价**

- 按字符串相等去重：只有完全一致的说明会被隐藏，改写过的说明仍会显示。
- 字号调整让卡片略高约 1px；布局测试与离屏目检确认没有重叠或裁切。

**验证**

`./scripts/build.sh --gate` 通过（973 tests / 1 ignored）；新增
`卡片不重复页面副标题` 遍历所有页面确认副标题只出现一次。效果页 / 常规页
离屏截图目检层级与首屏密度。

---

## ADR-192 实时预览去掉说明文字

**决定**

删掉画布上方的「实时预览」标题及其悬停提示，连同 i18n 键一起移除。
离开合由滚动触发、改设置恢复；画布高度保持 126 px，只是不再占用标题行。
示例图标上方的悬停气泡用应用名「NookSill」，不写泛化的「预览」。

**依据**

预览画布本身一眼可辨，标题和「向下滚动收起」提示都是解释显而易见之事的
多余元素，还把第一张设置卡推到折叠线下。删掉后首屏多出一行设置，画面
更像真实 Dock 的缩略场景而不是带说明书的演示。

**代价**

- 折叠没有显式按钮；用户只能靠滚动或改设置来恢复，这是刻意的简化。
- 依标题 click 做的往返测试随控件一起删除；折叠纯函数测试仍在。
- `Live preview` / `Scroll to fold; edit to unfold` 两键从三语表移除；
  已闲置的 `Preview` 键保留。

**验证**

`./scripts/build.sh --gate` 通过（973 tests / 1 ignored）；离屏截图确认
标题与提示消失、画布位置与卡片间距正常，组件页无回归。

---

## ADR-193 条目列表顺序与按钮分组

**决定**

条目列表按 `items` 索引正序绘制，顶行对应 Dock 最左侧；首行不画 ↑，末行不画 ↓。
点击条目名称直接进入编辑表单。行尾按钮按「移动 / 编辑删除」两组排列，
中间留 6 px 间隔。离屏截图工具增加 `items` 样例参数。

**依据**

旧实现倒序绘制却用正序索引发命令：↑ 在画面上把行往下推，方向反了。
首尾行保留无效箭头，点了也不动。名称只是静态文字，唯一的编辑入口是很小的
「编辑」按钮。改完后箭头语义与画面一致，无效操作不再出现。

**代价**

- 点击名称会进入编辑，不能用来选中文字；设置文案本来就不允许选中。
- 箭头仍是 `↑`/`↓` 字形，靠悬停提示说明方向；换成文字会挤掉标题宽度。
- `items` 样例只在截图工具里，不进入运行时配置。

**验证**

`./scripts/build.sh --gate` 通过（975 tests / 1 ignored；首次运行遇
GPU 设备移除，重跑通过，与本次 UI 改动无关）。新增
`条目顺序按钮按边界出现` 与 `点击条目名称直接编辑`；离屏截图确认按钮
对齐、首尾箭头隐藏、空行无明显错位。

---

## ADR-194 条目列表 / 图标视图与拖动排序

**决定**

Dock 条目卡右上提供「列表 / 图标」切换。两种视图都有拖拽把手，使用 egui
原生 `Sense::drag` 加最近单元格中心判定目标位置，松手只发一条
`Command::MoveItem(from, to - from)`；列表保留原有 ↑/↓ 作为键盘路径。
列表行左侧和图标格都显示应用缩略图，宿主按条目快照签名同步解码（上限 80），
无缩略图时用确定性色块 + 首字。分隔符画成短划线，仍可拖动。

**依据**

检索确认 egui_dnd 0.18 支持 egui 0.37，但它会引入新依赖，且命中即改本地
快照，与本项目「宿主持有真值、设置只发命令」的边界冲突。原生拖动手柄 +
最近中心判定足够覆盖列表和折行网格，并复用既有 `MoveItem` 命令。

**代价**

- 拖动只走指针；键盘排序仍在列表视图用 ↑/↓，图标格本身不再提供方向按钮。
- 缩略图在条目签名变化时批量解码，最多 80 个；其余走占位色块。
- 分隔符保留短划线视觉，不额外加说明文字，避免把排序区域变成图例。
- `items.rs` 越过 600 行，编辑表单拆到 `items_form.rs`；`normalize_nav` 与
  `disable_label_selection` 移出 `pages/mod.rs` 以过门禁。

**验证**

`./scripts/build.sh --gate` 通过（978 tests / 1 ignored）。新增
`条目视图可切换且保留拖拽把手`、`拖动把手可以排序条目` 与最近单元格
纯函数测试。离屏截图确认两种视图的把手、图标对齐与分隔符表现。

---

## ADR-195 拖动动效、标题行开关与顺序输入

**决定**

拖动时源行淡化、目标框呼吸、指针旁画紧凑幽灵标签；松手后目标框用 240 ms
淡出落位高亮。动效全用 painter，不改变布局。`card` 增加 `card_with_header`，
把「列表 / 图标」开关放到 Dock 条目卡标题行最右，不再占条目区。
分隔符在列表里是宽虚线带 + 居中「分隔符」，在图标视图是整格宽的虚线带。
编辑表单加「位置」数字输入（1..=N），改值直接发 `MoveItem`。

**依据**

上一版拖动只有静态目标描边，缺少「正在拖」的反馈；视图开关挤在内容首行，
分隔符和图标格比例也显得局促。数字输入补足指针之外的精确排序路径。
`Position` 键已存在，不为这一行新增文案。

**代价**

- 动效只用 `request_repaint_after(16ms)`；真实拖动手感依赖 egui 指针事件，
  离屏截图看不到幽灵标签。
- `card_with_header` 是第二个卡片入口，调用方要选对；原 `card` 保持不变，
  71 个既有调用点不受影响。
- 数字输入发命令后条目顺序由宿主更新，编辑态仍留在原索引；快照刷新后
  表单会对应新位置的条目。

**验证**

`./scripts/build.sh --gate` 通过（979 tests / 1 ignored）；新增
`order_input_maps_to_move_item_delta`、标题行开关位置断言与编辑表单
「位置」控件断言；离屏截图确认按钮在标题行、两视图分隔符与格子比例。

---

## ADR-196 分隔符的两套表现

**决定**

列表视图把分隔符画成贯通整行的细实线，线上压一个带底色的「分隔符」小标；
整行不再画图标块、种类标签、副标题或第二个同名标签。图标视图不用同一套
线条缩小版，而是画两块Dock 图标中间夹一条双竖线的微型示意，下方仍写
「分隔符」。两种画法都只改绘制，拖拽把手和命令按钮不变。

**依据**

上一版两种视图都用虚线，图标视图里只看到一小段抽象短线，既看不出它代表
Dock 上的间隔，也和列表的语义重复。列表需要「结构分割」的阅读方式，
图标格需要「这是 Dock 里的一个槽位」的具象方式，分开画才各司其职。

**代价**

- 两套绘制代码分别维护在 `separator_line` / `separator_gap`，共用语义只有
  文案与排序命令。
- 列表里分隔符不再是可点击名称标签；编辑入口仍是右侧「编辑」按钮。
- 图标视图的微型示意使用固定灰阶，亮暗主题各一套，不跟随强调色。

**验证**

`./scripts/build.sh --gate` 通过（979 tests / 1 ignored）；离屏截图确认
列表只剩一个线上标签、按钮对齐，图标格能看清两块图标与中间间隙。

---

## ADR-197 列表分隔线抗锯齿与图标视图的动态邻接

**决定**

列表分隔线按 `pixels_per_point` 把 y 坐标吸附到物理像素，并用薄的
`rect_filled` 代替 `line_segment`；标签 chip 同样用纯色填充，避免亚像素
边缘产生锯齿。图标视图的分隔格不再画两块一样的占位：左边取当前分隔符
前一个条目的图标，右边取后一个条目的图标；越界一侧改画虚线圆角方框。
列表视图仍是线上标签，不显示邻接图标。

**依据**

`line_segment` 在半像素位置不做抗锯齿，放大后边缘参差；相同占位图让
图标视图看起来像两个重复方块，无法表达「夹在哪两个条目之间」。邻接取图标
直接复用列表顺序和宿主线同步的缩略图，不需要新数据结构。

**代价**

- 相邻条目的缩略图未命中时走确定性色块 + 首字，虚线方框只用于真正越界。
- 像素吸附在缩放比例变化时会有不超过 1/ppp 的位置跳动，不影响布局。
- 列表分隔符仍不显示邻接图标；两套方案的语义差异刻意保留。

**验证**

`./scripts/build.sh --gate` 通过（980 tests / 1 ignored）；新增
`separator_neighbours_follow_bar_order`。离屏截图确认图标格左侧为上一个
条目图标、右侧为虚线方框，分隔线 chip 不再出现半像素硬边。

---

## ADR-198 分隔格间距与分组后端首轮加固

**决定**

图标视图分隔格把两侧图标缩到 16 px、半间距增到 18..30 px，让双竖线和图标
之间留出空白。分组后端做两件事：`merge_item` 先 `can_add_kid` 再移除源条目；
编辑入组、从组移出、解散组后清掉该槽的图标缓存，重建时重新取组图标。

**依据**

联网核对 Windows 任务栏的分组行为，组内 / 组间重排是长期存在的用户需求
（Windhawk 的 Taskbar reorder within/between groups 即为此）。本地审计发现两个
实缺口：`merge_item` 在校验容量前就 `remove(src)`，满组会吃掉条目；组图标由
前四个子项拼成，但编辑入组 / 移出 / 解散没有像拖放入组那样清缓存，会留下
旧拼图。Windows 外壳没有可用的托管分组 API，这里只做本地内存与缓存一致性。

**代价**

- `merge_item` 多一次 `can_add_kid`；失败路径不再修改 `items`。
- 成员变化都会触发一次组图标重取，比只改名字的路径多一次开销。
- 本轮不改组内任意目标位置移动，也不把「移出到指定位置」做成新命令；
  现有 UI 仍用「移出 / 前移 / 后移」与编辑表单的组选择。

**验证**

`./scripts/build.sh --gate` 通过（981 tests / 1 ignored）；新增
`full_group_rejects_merge_without_losing_the_item`，core group 17 项全过；
离屏截图确认分隔格图标与竖线不再重叠。

---

## ADR-199 图标视图的分隔带、整格拖动与正方形格子

**决定**

图标视图分隔格重画：两个邻居图标贴左右边缘，中央先画带圆角的浅色槽，再在
槽正中画一条竖线；两侧留白各约 10 px，线条不再贴图标。图标格不再画拖拽
把手，格子整体用 `Sense::CLICK | Sense::DRAG`，描边范围内任意位置可拖动，
点击仍进入编辑。格子边长固定 112 px，宽高相等。

**依据**

上一版把分隔线和图标挤在 40 px 见方的小 rect 里，双竖线看起来像图标的一部分；
用户要的是线在两个图标之间，不是贴着图标。整格拖动去掉瞄准把手，正方形
外框让网格更容易读成 Dock 槽位。`CLICK | DRAG` 保留点击编辑且不引入
`click_and_drag` 的确认延迟。

**代价**

- 正方形格子比旧的 112×86 高 26 px，首屏能放下的卡片少了。
- 整格按下即进入拖放判定，轻点后接轻微移动会取消点击编辑；这是 egui
  的点击 / 拖动共用语义。
- 分隔格中央槽用固定灰阶，不跟随强调色；邻居缩略图仍复用设置项的图标缓存。

**验证**

`./scripts/build.sh --gate` 通过（982 tests / 1 ignored）；新增
`图标视图整格可拖动`，并改视图测试确认网格无把手且格子 112 px；
离屏截图确认分隔线在两图标之间、外框正方形。

---

## ADR-200 列表分隔线的雨滴过渡

**决定**

列表分隔线不再从标签 chip 边缘直接伸出等宽细线。chip 右侧先画一个 26 px
的凸多边形：在 chip 边沿张开到约 12 px，高，再收窄到细线宽度；之后才接
常规细线。chip 左侧保留一小段短线。所有坐标按 `pixels_per_point` 吸附，
过渡用 `Shape::convex_polygon` 填充，避免描边抗锯齿不一致。

**依据**

检索 egui 绘制 API：`rect_filled` / `convex_polygon` 是填充图元，`line_segment`
是描边图元；两者在半像素坐标下的边缘表现不同，混用会出现接缝。用单一填充
形状做水滴过渡，细线也用填充矩形，接缝被 chip 覆盖，边缘一致。

**代价**

- 多一次多边形提交和两段填充矩形；分隔符行数量有限，开销可忽略。
- 水滴形状用固定几何参数，不随主题强调色变化；颜色跟随 `weak_text_color`。
- 过渡只在 chip 右侧；左侧仍是短线，保持结构分割的读法。

**验证**

`./scripts/build.sh --gate` 通过（983 tests / 1 ignored）；新增
`raindrop_tapers_from_the_chip_to_the_rule` 检查宽度单调收窄；
离屏截图确认 chip 右缘到细线的过渡呈水滴状且无硬边。

---

## ADR-201 雨滴缓坡与格子尺寸自适应

**决定**

取消上一版的独立雨滴头：标签 chip 的圆角右缘就是头部。从 chip 右缘延伸
38 px 的缓坡，由 20 段填充矩形组成，半高按 `1 + 6(1-t)^2` 收窄，颜色从
chip 底色线性过渡到细线色。图标格边长改为按可用宽度计算：
`cols = floor((avail + gap) / (96 + gap))`，每格 `(avail - gap*(cols-1))/cols`，
钳在 64..132；宽高始终相等，图标和标题按格边长取比例。

**依据**

上一版单独画多边形头，chip 已有圆角，两者之间出现接缝，且坡度太短显得突兀。
官方 `Painter` 文档确认 `rect_filled` 是填充图元，逐段填充可以在颜色与高度上
同时渐变而没有描边接口不一致的问题。格子固定 112 pt 在高 DPI 下逻辑宽度变窄，
列数与留白都会挤压；按可用宽度算边长才能同时适配 DPI 与窗口宽度。

**代价**

- 过渡从 1 个多边形变成 20 个小填充矩形，分隔符行数量有限，开销可忽略。
- 格子宽度不再是常量，测试只断言正方形与 96..132 区间。
- 极窄面板下钳到 64 pt 后网格仍可能横向溢出；此时卡片本身已经过窄。

**验证**

`./scripts/build.sh --gate` 通过（983 tests / 1 ignored）；更新
`raindrop_tapers_gently_and_blends_to_the_rule` 与格子正方形 / 区间断言；
离屏截图在 100% 与 150% DPI 下确认缓坡无接缝、格子仍正方形且可读。

---

## ADR-202 雨滴缓坡贯穿整条分割线

**决定**

雨滴的几何收窄与颜色渐变共用 chip 右缘到细线最右端的整段距离。半高按
`t / 0.42` 做二次收窄，颜色用 smoothstep 从 chip 底色过渡到线色，直到末端；
按每物理像素一段填充，不再用固定 20 段。

**依据**

上一版 38 px / 20 段每段约 2 px，色阶集中且宽度不均，肉眼看得出条带。
把渐变铺满整条线并按像素细分后，色差被摊到上百个色阶，末端才达到线色；
几何坡度也更长，符合用户「拉长、更缓」的要求。

**代价**

- 单个分隔符每帧提交约线长（物理像素数）个填充矩形；条数有限，开销可忽略。
- 收窄在 42% 处完成，之后是等宽线但颜色仍继续变化；这是有意的缓坡与渐变分离。
- 测试只覆盖几何收窄与颜色插值端点，不覆盖逐像素肉眼平滑度；靠离屏截图确认。

**验证**

`./scripts/build.sh --gate` 通过（983 tests / 1 ignored）；离屏截图确认
三角缓坡更长、色阶连续且渐变延伸到分割线最右端。

---

## ADR-203 设置窗口的抗锯齿基线

**决定**

设置窗口固定至少 4x MSAA，不跟随 Dock 的 1x/2x 省内存设置；形状
feathering 从默认 1.0 提到 1.4，关闭预栅格圆盘；关闭按钮的斜线改用
填充四边形，不再用无 feathering 的 `line_segment`。

**依据**

`gpu::msaa_preference()` 是全局的，Dock 为了省显存选 1x/2x 时设置窗口也一起
退化；设置界面是文字与圆角卡片为主、刷新频率低，4x 的显存代价可以接受。
egui 文档确认 `feathering` 只影响形状不影响文字，1.4 是肉眼更平滑但尚未明显
发虚的折中；`line_segment` 是描边图元，不参与 feathering，斜线关闭符最容易
露出阶梯。

**代价**

- 设置窗口比跟随 Dock 配置多占一份 MSAA 颜色附件；关闭窗口即释放。
- feathering 1.4 让极细边框略柔，换取圆角与图标边缘更连续。
- 关闭符从两条线段变成两个四边形，顶点数增加可忽略。

**验证**

`./scripts/build.sh --gate` 通过（998 tests / 1 ignored）。离屏截图对比默认与
`feather=1.4`：圆角与圆点更平滑，文字未明显发虚。未做真机 GPU 目视对比，
实际观感受显示器缩放与主题影响。

---

## ADR-204 雨滴改用带羽化边的渐变网格

**决定**

雨滴不再用逐段填充矩形。改为一条三角形带：每个采样点生成四个顶点
（上羽化、上沿、下沿、下羽化），顶点色按 smoothstep 从 chip 底色过渡到
线色，上下各留 1.5 px 透明羽化带；每物理像素采样 8 次。chip 仍在最后绘制，
右缘即雨滴头。

**依据**

逐段矩形虽然每像素采样，但轮廓是水平边叠出来的台阶，1 px 的高度跳变在
4x 放大下仍然清楚；颜色也是离散块。网格让轮廓与颜色都在顶点间插值，羽化
带把剩余的子像素台阶抹平。这比继续加密矩形更直接，也不会引入新的依赖。

**代价**

- 单条分隔线约 2400 个顶点、约 7200 个索引（线长约 300 px）；分隔符数量
  有限，可接受。
- 1.5 px 羽化会让雨滴边缘略软，暗色主题下更明显。
- 网格没有 clip 之外的自动裁剪，仍依赖调用方给的 rect；越界不会绘制。

**验证**

`./scripts/build.sh --gate` 通过（998 tests / 1 ignored）；4x 最近邻裁剪
截图确认轮廓无台阶、渐变连续；`raindrop_tapers_gently_and_blends_to_the_rule`
继续覆盖几何与颜色端点。

---

## ADR-205 设置窗口抗锯齿优先

**决定**

设置窗口把 MSAA 下限从 4 提到 8；feathering 从 1.4 提到 1.8；关闭
`round_rects_to_pixels` 与 `round_line_segments_to_pixels`，让圆角、描边和
斜线优先平滑而不是贴像素。文字仍保留像素对齐。仍关闭预栅格圆盘。

**依据**

用户明确要求设置窗口优先画质。8x 需要适配器支持
`TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES` 与 X8 格式特性，`resolve_samples`
在缺失时回落到 4 或 1，不会因请求 8x 而失败。关闭像素对齐后，圆角与
细描边不再被量化到整像素；feathering 1.8 进一步覆盖几何边缘。菜单、模态、
下拉都在同一个 egui 上下文里，自动获得同一套设置。

**代价**

- 8x 颜色附件约为 4x 的两倍；设置窗口常驻时多占十几 MB，关闭即释放。
- 1.8 px feathering 让极细边框略柔；关闭像素对齐会让 1 px 线不再绝对锐利。
- 仅设置窗口；Dock 本体的 MSAA 仍按省内存策略走。

**验证**

`./scripts/build.sh --gate` 通过（998 tests / 1 ignored）；新增
`resolve_samples(8, ..., true) == 8` 与无特性时回落 4 的断言；离屏截图
以 feather=1.8 / 不吸附圆角确认圆角与圆点更平滑、文字仍可读。8x 真机
观感需在支持 X8 的机器上确认；不支持时实际为 4x。

---

---

## ADR-210 hook 的跨进程参数走命名共享内存

**决定**

`nooksill-menu-hook` 新增 `tone.rs`：Dock 在 `install(bg, dock)` 里把菜单背景色
与自己的窗口句柄写进 16 字节的页文件映射 `Local\NookSillMenuHook`
（`magic / bg / dock`），注入到其它 GUI 进程的副本首次进入 `hook_proc` 时
`OpenFileMappingW` 打开一次并缓存视图，之后每条消息只做一次内存读。
映射打不开或 `magic` 不符时回退到编译期默认值，不再重试。

**依据**

`install` 只在 Dock 进程执行，而 `BG` / `DOCK` 是进程内 static，所以注入副本
永远拿到编译期默认值。实测 `MenuTheme=light` 时 boot 传的 `0x00F4F6F8` 出不了
Dock 进程，第三方应用的 `#32768` 菜单背景恒为深色 `0x0021262B`；托盘变化的
`PostMessage` 通知同理只在 Dock 自己的进程里有效。共享内存比广播消息可靠：
不依赖窗口存在，也不受消息节流影响。

**代价**

- 每个注入进程多一个 16 字节映射视图，进程生命周期内不卸载。
- Dock 退出且所有视图关闭后映射消失，残留的 subclass 退回默认深色；
  `MISSING` 一次性缓存让「映射后创建」的情况不会被重新探测。
- 主题切换需要 Dock 重新 `publish`（当前只在 boot 调一次）。

**验证**

`tone.rs` 单测覆盖发布后回读与名字 NUL 结尾；本轮未构建。

---

## ADR-211 托盘快照：死槽回收、单次读写与有界锁

**决定**

`notify.rs` 的写入路径改成：锁外光栅化图标 → 拿锁 → 读一次快照 → 算槽位 →
就地填充 → 写一次 → 放锁 → 通知 Dock。槽位查找顺序为
「同 key（hwnd + id + pid + 完整 GUID）→ 空槽 → `IsWindow` 判定已销毁的
owner → 追加新槽」，`NIM_DELETE` 只走前两步。缓存互斥量等待从 `INFINITE`
改为 200 ms，超时放弃本次写。`TrayCache::write` 去掉 `sync_all`。

**依据**

实测 `%LOCALAPPDATA%\NookSill\tray-icons.bin` 有 43 槽 41 用，而不同应用只有
10 个：崩溃或重启的进程不会发 `NIM_DELETE`，槽位永久残留。旧逻辑在 64 槽写满
后 `slot_for` 返回 `None`，新注册被静默丢弃。同时每次托盘更新（音量、Steam
下载速度）都在第三方应用的 UI 线程里读一遍 432 KB、写一遍 432 KB 并 fsync，
且旧实现 `prepare` + `commit` 各读一次。`INFINITE` 等待意味着任一持锁进程
挂起会冻结所有托盘应用的 UI 线程。

**代价**

- 写盘仍是全量重写（原子 rename 需要整文件），本轮不做增量或共享内存缓存。
- 死槽判定用 `IsWindow`：owner 窗口已销毁但图标仍应显示的注册会被回收。
- 超时放弃写入会让这次注册不进快照，靠应用后续 `NIM_MODIFY` 或下次注册补上。
- 去掉 `sync_all` 后掉电可能丢最后一次快照；快照是派生数据，可接受。

**验证**

新增单测覆盖 pid 隔离、GUID 隔离、空槽优先、满槽回收死槽、DELETE 不回收；
`in_image` / `image_size` / `name_in_image` 覆盖越界 RVA。本轮未构建。

**第二轮追加（同一轮审查）**

- **幂等写**：`fill` 后与原槽比较，内容未变则不写盘、不 bump `sequence`、不通知
  Dock。实测大量应用周期性重发完全相同的 `NIM_MODIFY`，旧实现每次都重写
  432 KB。`NIM_DELETE` 命中空槽同理直接返回。
- **回调 id 修正**：`entry.callback_id` 恒为 `NOTIFYICONDATAW.uID`。此前 GUID 注册
  把它写成 GUID 前 4 字节，而 Windows 的托盘回调 `wParam` 始终是 `uID`，点击
  GUID 图标会打错 id。槽位匹配改为「有 GUID 比 GUID，无 GUID 比 `uID`」，
  旧缓存里的 GUID 条目靠 `entry.guid` 仍能命中并被就地修正。
- **读侧窗口校验**：`tray_ui::cache::enumerate` 增加 `IsWindow(owner_hwnd)` 过滤。
  `usable` 保持纯逻辑以免动既有测试。
- **`hook_proc` 节流**：模块重扫改为每 32 条消息一次（首条必扫），去掉每条消息
  一次的 `GetTickCount64` + CAS。

代价：幂等写依赖 `TrayCacheEntry: PartialEq`，字段新增时自动纳入比较；
读侧窗口过滤会丢掉「窗口已销毁但图标仍应显示」的罕见注册。

---

## ADR-212 hook DLL 加载器只认本版本的打包槽位

**决定**

`nooksill_gpu::menu_hook::dll_path` 从「任意 `nooksill-menu-hook*.dll` 里取 mtime
最新」收紧为只接受 `nooksill-menu-hook-<nooksill_core::VERSION>.dll`、
同名 `.next.dll`，以及 `update::stage` 在文件被占用时生成的
`<VERSION>-<n>.dll`。其余同目录文件一律忽略。

**依据**

加载器把选中的 DLL 注入**所有** GUI 进程，而目录通常可写（便携模式就是 exe
旁边）。旧规则下任何放进该目录、名字带前缀的 DLL 都会在 Dock 启动时被注入。
`probe.rs` 的 PE / 架构 / W+X 节 / magic / caps 检查只能挡住畸形文件，挡不住
构造过的文件。

**代价**

- 这**不构成**对「同级权限覆盖同名文件」的防护：那需要代码签名或把 DLL 放进
  不可写目录，本轮都没有做。
- 版本号对不上的残留 DLL 会被忽略，表现为菜单背景退化为应用自带，而不是报错。
- debug 构建的版本串含 `-<构建号>-<sha>`，白名单按整串匹配，`-<n>` 后缀只在
  整串之后才被接受。

**验证**

新增 `only_this_builds_slots_are_injectable` 覆盖四个接受与四个拒绝的名字；
本轮未构建。

**第三轮追加：TOFU 摘要 + 主题即时生效**

- **TOFU**：`nooksill_core::hook_trust` 记住加载器首次接受的 SHA-256
  （`%LOCALAPPDATA%\NookSill\menu-hook.sha256`），之后摘要不符就拒绝注入；
  `update::stage` 替换 hook 后重算并刷新记录，删掉记录文件即重新信任。
  它挡的是「目录里被换成另一个 DLL」，**挡不住**同级权限同时改写记录，
  那仍需代码签名。
- **主题即时生效**：`menu_hook` 缓存 `install` 导出地址与上次发布的颜色，
  新增 `sync_background(bg, hwnd)`；四处在打开原生菜单前按 `MenuTheme` 调用，
  颜色未变时直接返回。修掉「切主题后第三方菜单背景要重启 Dock 才变」。

代价：`sync_background` 依赖 `install` 已成功（未安装时静默不做事）；
TOFU 记录丢失时会重新信任当前 DLL。

---

## ADR-213 托盘快照改为命名共享内存 + seqlock

**决定**

托盘图标快照从 `%LOCALAPPDATA%\NookSill\tray-icons.bin` 改为命名页文件映射
`Local\NookSillTrayIcons`（24 字节头 + 64 槽 × 10 064 字节 ≈ 644 KB）。
新增 `nooksill-shm` crate 承载 `#[repr(C)]` 布局与读写封装：menu-hook 写、
platform 读，两者都依赖它；`nooksill-core::tray_cache` 的文件格式降级为读侧
回退，hook 不再写文件，也不再需要 `Local\NookSillTrayCache` 互斥量。

并发用 seqlock：`Header::sequence` 在写入期间为奇数、写入结束为偶数；读侧
`Reader::snapshot` 读到奇数或前后 sequence 不一致就重试，最多 4 次。写侧
`begin()` / `end()` 各加一，永不阻塞。头部字段全部是原子类型，槽位用
`read_volatile` / `write_volatile`。

**依据**

- 文件方案即使去掉 `sync_all`、加幂等写，每次内容变化仍要在**第三方应用的
  UI 线程**里写 432 KB 并 `rename`；共享内存只剩一次 memcpy。互斥量还要在
  别人线程上等待（已改为 200 ms 超时，ADR-211），seqlock 让写侧完全不等。
- `nooksill-core` 是 `unsafe_code = "forbid"` 且明令禁止 Win32 依赖，映射层
  放不进 core；单独一个小 crate 比在 menu-hook 与 platform 各写一份映射代码
  更省，且注入 DLL 只多链一个几十 KB 的 crate。
- **对照 Windhawk `tray-overflow-list` 0.1.8.8**（HeyOkay，GPL-3.0-only，
  衍生自 Ris Peng 的 System Tray Folders 与 m417z 的 tray mods）：它在
  `explorer.exe` 内部 hook `LoadLibraryExW`，用符号解析出的
  `IID_INotificationAreaIcon6` 等**未公开内部接口**读取图标，并对每次
  `QueryInterface` 结果做 **vtable 校验**（`*(void**)result == expectedVftable`）
  才调用符号解析出的方法；应用名取自 exe 的 `AppFriendlyName` 而不是 tooltip；
  剥离 `.Root` / `.App` / `.Runner` 后缀；保留原生控件处理点击、右键与拖动。
  它自己写明「uses internal tray interfaces, so Windows updates can affect
  compatibility」。
  我们的路线是 hook **公开** API（`Shell_NotifyIconW` 的 IAT +
  `Shell_NotifyIconGetRect`），拿不到 `AppFriendlyName`，但不会因 Windows 更新
  失效——这是继续走公开 API 的直接理由。
- 从它借鉴的三点：vtable 校验的思路对应我们对 IAT 补丁做的 `SizeOfImage`
  边界校验（ADR-211）；「应用名来自 exe」对应读侧 `fallback_label` 用 exe
  stem 兜底；「保留原生控件处理点击与右键」对应我们四层回退链（回调消息 →
  真实点击 → UIA 按钮 → `Shell_NotifyIconGetRect`）。

**代价**

- 映射固定约 644 KB（页文件，按需提交）；64 槽写满且全是活槽时新注册仍被
  丢弃，这一点与文件方案相同。
- 读侧撕裂：4 次重试后仍不一致就接受最后一次拷贝，靠下一次刷新修正。
- 跨进程写同一槽是数据竞争，seqlock 只保证读侧一致性，不提供写侧互斥；
  同 key 的并发写实际上由同进程串行化（`Shell_NotifyIconW` 在 owner 的 UI
  线程上被调用）。
- 新旧组合：新 DLL + 旧 Dock 读不到映射会回退到文件（面板为空，直到
  exe 与 DLL 一起更新）；旧 DLL + 新 Dock 仍走文件回退，可正常工作。

**验证**

实测：`CreateFileMappingW` 之后立刻 `CloseHandle` 会让 `OpenFileMappingW` 返回
`ERROR_FILE_NOT_FOUND`——映射视图并不保活命名空间里的 section 对象，所以两侧都把
section 句柄存进 static 保留到进程结束（`WRITER_HANDLE` / `READER_HANDLE`）。

`./scripts/build.sh --gate` 通过；`nooksill-shm` 5 项单测覆盖
头部对齐、槽位往返、读侧全量拷贝与名字；`notify` 的槽位测试改为切片版并新增
`the_used_count_follows_the_write`；`platform` 快照测试改为不依赖文件是否
存在。真机注入与面板刷新未验证。

---

## ADR-214 托盘内部符号解析层（tray-overflow-list 路线的第一阶段）

**决定**

新增 `nooksill-tray-syms` crate：从 `SystemTray.dll` 的 PE CodeView 记录读 PDB
GUID + Age，按需从 `msdl.microsoft.com` 下载 PDB（缓存到 `<root>/<guid><age>/`），
用 DbgHelp 枚举符号并按 **mangled 名片段**匹配 10 个内部目标，输出 RVA 表并缓存到
`tray-symbols.txt`。本阶段只做解析：不注入、不改任何运行时行为，托盘数据仍全部来自
`Shell_NotifyIconW` hook。

10 个目标：`OverflowXamlIslandManager::Show`、`NotificationAreaOverflow::Measure`、
`IIconConfiguration` / `INotificationAreaIconsDataModel` / `IIconContentViewModel`
三个 IID、对应三个实现 vftable，以及 `get_DataModel` / `get_UDKObject` 两个 getter。

**依据**

- tray-overflow-list 的读取路径依赖未公开 WinRT 接口，其 IID、vftable 与 getter
  只存在于 PDB 符号（它用 `WindhawkUtils::SYMBOL_HOOK` 按完整签名解析）。
- 本机实测（Win11 26H2，`SystemTray.dll` 2 079 744 B，PDB 11 276 288 B，
  GUID `29673E4E115F47A98F516AC7FB96661C` age 1）：PDB 可匿名下载；DbgHelp 枚举到
  36 175 个符号；10/10 目标按 mangled 片段命中，RVA 分别为
  `Show 0xbdf84`、`Measure 0xbcfdc`、`get_DataModel 0x37790`、`get_UDKObject 0xba770`，
  三个 IID 与三个 vftable 落在 `0x19xxxx`–`0x1axxxx` 数据段。
- 匹配必须限定 mangled 名（以 `?` 开头）：同一目标的 private 记录（catch thunk，
  名字带 `` `1'::catch$5 `` 后缀）地址不同，误匹配会拿到 catch thunk 而不是实现。
- 符号服务器目录用 GUID 的 struct 形式（Data1/Data2/Data3 小端）；逐字节 hex 会 404。
  与 ADR-213 同类：句柄必须在枚举结束前保留。

**代价**

- 依赖微软符号服务器：离线且无缓存时解析失败。
- mangled 名随编译器与 Windows 版本变化，每个更新都要重新解析；缓存按 GUID + Age
  自动失效，所以不会拿旧 RVA 套新 DLL。
- 首次解析要下载 11 MB PDB 并枚举 3.6 万符号；缓存命中后实测 0.2 s。
- 本阶段不改变任何运行时行为，收益要等下一阶段接入才有。

**第二阶段（已实施）**

1. `nooksill-detour`：x64 内联 hook（12 字节 `mov rax, imm64; jmp rax` + trampoline +
   RIP 相对重定位 + 保守长度解码器）。未知编码直接拒绝安装，不做盲改。
   单测在本进程内真实 hook 一个函数并还原。
2. `nooksill-core::tray_syms::LABELS`：RVA 表的槽位顺序，两端共用，避免注入 DLL 链接
   DbgHelp / WinHTTP。
3. `nooksill-shm::SymsTable`（`Local\NookSillTraySyms`）：Dock 发布 RVA，注入副本只读。
4. `nooksill_gpu::tray_syms::publish_if_enabled()`：boot 时调用，由
   `NOOKSILL_TRAY_SYMS` 环境变量开关（默认关，首次要下 11 MB PDB）。
5. 实测坑：WinHTTP 默认协商 TLS 1.0，符号服务器拒绝；必须显式
   `WINHTTP_OPTION_SECURE_PROTOCOLS = TLS 1.2`。

**第三阶段（已实施：只读探针）**

1. 注入 DLL 在 `explorer.exe` 内用 `nooksill-detour` 挂 `Show` / `Measure`
   （`menu-hook/probe.rs`）。只在进程是 `explorer.exe`、`SystemTray.dll` 已加载、
   Dock 发布了 RVA 时安装，任一条件不满足就静默跳过。
2. 两个 hook **只记录**调用次数与 `this` 指针，然后原样转发给 trampoline：不读任何
   内部接口、不改行为。参数原样传递，所以即使签名理解有偏差也不会破坏调用。
3. 遥测写在 `SymsTable` 的 `probe_state` / `show_calls` / `measure_calls` /
   `show_self` / `measure_self`，Dock 侧用 `tray_probe` example 读。
4. 开关就是 `NOOKSILL_TRAY_SYMS`：不设就不发布 RVA，探针也就不会安装。

**第四阶段（尚未实施）**

1. 探针稳定后，用 vtable 校验 + XAML 成员反射读 `IconViewModel` 的
   `AppFriendlyName`、tooltip 与溢出区状态。
2. 结果写进现有托盘快照作为补充字段。**位图与回调仍由 `Shell_NotifyIconW` hook 提供**：
   tray-overflow-list 不产出图标位图，它复用 explorer 自己的 XAML 图标元素。

---

## ADR-215 全局钩子热路径只允许纯原子操作

**决定**

`hook_proc` 里新增的探针计数改成「已缓存的指针 + 一次原子加」，删掉所有映射打开、
内存分配与文件 IO。`install_if_explorer` 的进程判定改为直接比较 UTF-16 缓冲区，
不再构造 `String`。只有确认是 explorer 之后才打开共享映射。

**依据**

事故记录：2026-12-05 13:19，在 `hook_proc` 里加入 `log_first_entry()`（
`std::env::temp_dir` + `format!` + `OpenOptions::append`）后，桌面所有 GUI 进程
先后崩溃，explorer 重启多次才恢复。

`hook_proc` 由全局 `WH_GETMESSAGE` 注入到**每个** GUI 进程，并在其消息路径上执行。
任何一次分配、加锁或 IO 都可能在该进程的加载器上下文里失败或被拒绝，而崩溃的是
**宿主应用**，不是 Dock：一个轻量级诊断把整个桌面拖下水。

**代价**

- 探针只能报告「装没装上」，不再能区分「钩子没进进程」；这类问题必须在开发期用
  独立进程验证，不能靠线上遥测。
- 相关诊断能力转移到 Dock 侧（`bump_hook_calls`），注入侧保持零风险。

**验证**

回滚后 `./scripts/build.sh --gate` 通过；重启 explorer 与 Dock 后 shell 进程
（explorer / ShellExperienceHost / StartMenuExperienceHost / SearchHost / dwm /
sihost / ctfmon）全部存活。探针的 detour 仍未在 explorer 生效，原因待查。

---

## ADR-216 内联 detour 被 CFG 挡住，explorer 路线到此为止

**决定**

保留符号解析、远程注入与遥测，**不再启用 detour**。`NOOKSILL_TRAY_DETOUR`
默认不设，Dock 只把 DLL 注入 shell 并上报 `SystemTray.dll` 基址，不 patch 任何
live 代码。

**依据**

事故序列（2026-12-05）：

1. 首次注入后点隐藏图标区 → explorer 崩溃。
2. 修掉 `ProbeSink` 的只读视图后重试 → explorer 无响应。
3. 离线验证解码正确（`Show` span 15 字节、`Measure` span 13 字节，均无 RIP 相对
   操作数），hook 已是纯转发，问题不在 patch 机制本身。

剩下的解释是 **Control Flow Guard**：`SystemTray.dll` 是系统组件并启用了 CFG，
跳板里的 `jmp rax` 指向不在 CFG 位图内的 hook 地址，会被拦截。tray-overflow-list
走的是 Windhawk 的 hook 引擎，它处理了这一点，我们没有。

**代价**

- `AppFriendlyName` 拿不到，托盘面板继续用 tooltip / exe stem / UIA 的 `Name`。
- 已投入的 `nooksill-tray-syms`、`nooksill-detour`、注入与遥测保留在仓库里，
  将来若实现 CFG 兼容跳板可以直接接上。

**验证**

`./scripts/build.sh --gate` 通过；`inspect_target` 离线确认两个目标的解码结果；
不设 `NOOKSILL_TRAY_DETOUR` 时 explorer 注入后稳定（`probe state: 1` 只在显式开启
时出现，`SystemTray base` 正常上报，无崩溃）。

---

## ADR-217 WinRT 类型反射在 explorer 内卡住，XAML 路线止步

**决定**

保留 `Application::Current()` 与 `IInspectable::GetIids` 的只读探测，移除
`IXamlMetadataProvider::GetXamlType` 调用。不再尝试通过公开 WinRT 拿到
`SystemTray.IconViewModel`。

**依据**

IID 与 vtable 槽位用反射 WinSDK 元数据取得，并在本进程用 `winrt_probe` 验证：
`IVisualTreeHelperStatics` 的 `GetChildrenCount` 在槽 11，
`IApplicationStatics::get_Current` 在槽 6，`IXamlMetadataProvider::GetXamlType`
在槽 6，`IXamlType::GetMember` 在槽 20 —— 激活成功，错误码符合预期。

注入 explorer 后 `Application::Current()` 返回非空，`GetIids` 列出 14 个接口：
`IApplication` / `IApplication2` / `IApplication3` / `IApplicationOverrides` /
`IApplicationOverrides2` / `IXamlMetadataProvider` 及 IInspectable 家族。三个
Application 接口都没有窗口或根元素访问器，所以视觉树无法从 Application 到达。
两个未识别 IID 不在 WinRT 元数据里，其中 `B3AB45D8-…` 落在
`Windows.UI.Xaml.dll` 内部。

实际调用 `GetXamlType(L"SystemTray.IconViewModel")` 时，注入线程在五个进程里
都完成了 `IXamlMetadataProvider` 的 QI（S_OK），但调用本身再没返回 —— 诊断文件
停在 QI 那一行。这与 detour 的 CFG 失败叠加，说明内部接口在没有正确初始化
上下文的外来线程上不可安全调用。

**代价**

- `AppFriendlyName` 仍拿不到；面板继续用 tooltip / EXE stem / UIA 的 Name。
- 已验证的 IID、槽位与接口转储保留在仓库里，换 Windows 版本时可直接复测。

**验证**

移除该调用后 `./scripts/build.sh --gate` 通过；explorer 存活，遥测仍能读到
`Application::Current()` 与完整 IID 列表。

# Jedi 桌面体验实施与验收

设计基准为本机 designs/jedi-personal-agent/project/canvas.json 的 29 张画板。界面结构、导航和状态流以设计稿为准。数据由实际 store、原生接口和用户选择提供。原型内的示例内容、模拟执行计时器和假成功提示不应进入应用。

## 交付分工

| ZCode 工作单 | 画板 | 集成及验收条件 |
|---|---|---|
| shell | 01、13、14 | 顶栏保留原生窗口操作。应用固定、取消、排序、折叠与重启恢复。设置、通知、托盘和快捷入口可达 |
| home | 01、03、08、09 | 直接开始个人对话。搜索打开正确会话或计划。项目绑定目录。上下文逐项可见、可取消且不会因页面加载自动发送 |
| chat | 02、06 | 执行详情默认收起。真实授权仅作用于当前请求。拒绝、取消、失败和恢复一致。跨页面不丢草稿 |
| tools | 07 | 桌面工具提供六项入口、截图问答和固定筛选。应用固定状态与侧栏同步。 |
| tasks | 04、05、06 | 在独立路由管理计划和历史。通知按运行 ID 定位。引用报告不会自动发送 |
| settings | 10、11、12 | 独立页面和设置导航。切换分类后返回原页面。主题及偏好重启保留。权限策略与实际执行一致 |
| wall | 15、16 | 真实图库、分类搜索、当前桌面、预览、六种布局和失败恢复 |
| hosts | 17 至 20 | 本地分组、远程订阅、编辑、冲突比较及确认。拒绝不写入，失败不显示成功 |
| capture | 21 至 26 | 真实图库、批量操作、标注、长截图、贴图、美化、OCR、录屏和问答。裸窗口独立 |
| pod | 27 至 29、06 | RSS 和 OPML、节目与单集、播放进度、历史、稍后听、摘要入口。按稳定身份区分同名节目 |

## 架构边界

- 主入口 /home。保留 /agents、/agents/chat、/chat、/skills、/hosts、/wallpapers、/podcast、/screenshot 及独立截图窗口地址。新路由按需加载。导航保存来源位置，禁止在 URL 中传递提示词、文件路径或正文。
- 共享状态由现有 Pinia 和 composable 管理。仅在明确提交时消费一次待发送内容。已有群组与原生会话继续使用原身份，不能把新请求误投到当前打开的旧会话。
- /settings/general、/settings/agents、/settings/privacy 共用设置页面。设置切换不覆盖返回目标。全局播放器和任务订阅生命周期独立于页面。
- 新增文案放在各工作单独立的 desktop-工作单-zh/en.ts 中，导出默认字面对象。语言包聚合到 desktop.工作单，沿用项目翻译契约检查。
- 真实功能不可用时明确呈现原因和恢复方式。未授权的数据不可自动进入模型上下文。系统文件操作继续走现有原生边界。

## 接续与验收

本机调度目录为 .zcode/implementation，工作单在 cards.json。运行 node .zcode/implementation/queue.mjs status 检查进度。running 需要核对 PID 与实际改动，review 仅表示待审。中断时核对残留进程、分支和落盘改动，禁止重复派发正在运行的单。ZCode 的额度等待按其实际服务限制执行，禁止切换账号绕过。

每单以文件差异、离线测试、页面证据和遗留项作为评审依据。最终运行 pnpm verify。若有 Rust 改动，额外执行 cargo fmt --all --check、cargo clippy --locked --all-targets、cargo test --locked。Windows 原生窗口、跨平台权限和热键需单独记录验证范围。未确认的项目不能标为已上线或已通过。
## 本轮验证记录

- 生产构建在 Windows Edge 以亮色 1320 × 880 和暗色 980 × 600 各执行 16 条离线流程。按 canvas.json 编号留存 29 组截图。对照页逐页解码验证 58 张图片，并实测放大、退出和键盘翻页。两种主题采用不同窗口尺寸，不能直接作同尺寸像素比较。
- 从截图和播客详情进入快速问答，关闭后保留来源页面。首页导入图片保留已输入问题，关闭不启动执行器。报告阅读按 Esc 后焦点回到入口，追问回填草稿。会话回放覆盖列表延迟返回和发送期间重新进入页面。
- 壁纸覆盖六种布局与加载失败重试。Hosts 覆盖本地条目、远程订阅、冲突预览和写入失败回滚。截图覆盖原图尺寸标注、切换美化、OCR 和录制工具栏暂停。播客以本地静音样本检查播放请求。
- 独立 Windows WebView2 宿主 151.0.4129.93 完成 8 步导航，复核首页、常规设置、权限、壁纸、截图、Hosts、播客的路由和页面宽度。项目空间另测无效文件、取消慢请求、目录绑定、刷新与进入对话。
- Rust 格式检查、Clippy 和测试命令成功。333 项通过，4 项忽略。前端验证通过 20 组回放及生产构建。构建仍提示部分分块超过 500 kB。
- 以上界面验证采用隔离数据和模拟原生接口。未在完整 Tauri 进程中改变系统壁纸或 Hosts，未实测系统热键、屏幕采集、录屏、真实订阅服务、外部助手授权或 macOS 和 Linux。桌面发布验收仍需在隔离系统上覆盖这些场景。

## Windows Tauri 窗口回归

先在仓库根目录运行 pnpm verify 生成 dist，再进入 src-tauri 串行执行以下命令。Windows 会锁住运行中的示例文件，避免同时运行 cargo test。

```powershell
cargo run --locked --example desktop_smoke --features custom-protocol
```

独立示例从生产构建加载页面，使用临时 WebView2 数据目录和隐藏的无边框 Tauri 窗口。未注册 Jedi 业务命令、托盘、全局热键和后台任务。测试检查路由、非空正文、页面滚动宽度，以及视口与原生客户区尺寸一致性。首次实测首页和常规设置为 1200 × 738，调整窗口后权限页、首页、壁纸、截图、Hosts、播客均为 980 × 600。8 步全部通过。

程序调整窗口大小可以绕过交互式最小尺寸限制。此检查只证明目标尺寸下的页面表现，拖动边界、实际业务数据、系统写入和完整主进程生命周期需另测。示例启动时报告缺少默认图标资源，退出时 WebView2 报告窗口类注销错误 1412，进程返回 0。保留这两项诊断待复查。

### 设置交互复测

Windows 独立 Tauri 示例已扩展至 11 步导航。从播客打开设置，切换到权限页，再点返回，实际回到播客。另有 4 项主题断言，依次切换深色、浅色、深色，随后重新加载文档。每步同时核对 DOM 主题、按钮选中状态、临时 WebView 本地存储和原生 IPC 接收值。

修复前从深色切回浅色时，测试命令未收到图标更新。修复后 4 项均通过。主窗口持有系统主题监听器，页面切换不会移除监听。离线模拟另测延迟读取、系统主题变化和卸载清理。示例仅注册记录布尔值的测试命令，未验证真实托盘图标绘制、系统偏好写入或进程重启。

### 跨进程偏好恢复与 Windows 资源

同一条 desktop_smoke 命令现在由父进程建立独立临时目录，按顺序启动三个测试进程。首个进程完成上述导航和主题检查后以深色退出。第二个进程在点击主题之前验证深色已恢复，切换为浅色并退出。第三个进程验证浅色已恢复。每次均要求按钮、文档主题、WebView 本地存储及原生测试命令的值一致。父进程检查每个子进程的退出码。

三个进程复测成功。Windows MSVC 示例直接链接 Tauri 构建生成的 resource.lib，使用与主程序相同的图标与 Common Controls 清单，默认图标资源警告已消失。WebView2 退出诊断 1412 仍出现。该测试覆盖独立 Tauri 进程的 WebView 偏好恢复，尚未覆盖主程序的插件存储、真实托盘或开机启动。

### 真实存储插件与旧偏好兼容

前端原先根据可选全局对象 __TAURI__ 选择存储。在当前桌面配置下，注册 Store 插件后仍只使用 WebView 本地存储。首次复现时降级组通过，插件组选择深色后文件断言失败。现改用 Tauri 核心 API 的 isTauri()，每个文档只初始化一次存储。插件缺少某个键时仍读取旧 WebView 偏好，成功保存该键后清理对应旧值，删除操作同时清理两处。两处已有同名值时以插件为准。

desktop_smoke 每次运行分两组共六个进程。第一组模拟目录不可用，复用临时 WebView 目录。第二组注册真实 Store 插件，把 ensure_jedi_dir 重定向到临时工作目录，每次启动换全新的 WebView 目录。首次注入旧版浅色偏好，确认界面恢复，再依次切换深浅色，断言实际 settings.json 值、旧键清理和重启恢复。两组均通过，未访问真实用户设置目录。尚未实测插件短暂失效期间的新值与已有原生值冲突时的恢复策略。

### 插件故障恢复

桌面端在插件不可用或保存失败时按键保留本次修改或删除标记。下次读取该键时先尝试同步，原生保存成功后才清理记录。同一文档内对同一键的操作按调用顺序执行。未标记的旧版缓存仍仅在原生值缺失时读取。插件打开失败后当前文档继续使用降级存储，重新加载时再次尝试打开。

Windows 独立窗口回归从六个进程扩展到九个。新增场景先保留原生浅色设置，模拟目录不可用时改深色，再恢复插件并复用故障期间的 WebView，最后换全新 WebView 复查。修复前恢复时实际读到浅色，修复后连续两次读到深色并核对 settings.json。scripts/desktop-storage-replay.cjs 另用离线模拟验证删除、保存失败重试及同步与新写入的先后顺序。pnpm verify 通过 21 组回放。没有覆盖多个窗口同时修改同一键的冲突。

### 截图快捷键冲突与恢复

复现条件为原生仍绑定 F1，保存值 Ctrl+F3 被占用。修复前界面错误显示 Ctrl+F3。当前只在原生确认后展示新值，失败时回读当前绑定，无绑定时设置页显示未绑定，截图页不展示错误按键。延迟返回的启动偏好不能覆盖用户换绑，同时只允许一个换绑请求。

scripts/desktop-hotkey-replay.cjs 覆盖换绑失败、无绑定、延迟读取和并发请求。Edge 980 × 600 加载生产构建，在模拟原生接口下分别从 F1 和空绑定启动，验证冲突提示、重新录入 Ctrl+Alt+S、错误清除与恢复 F1。真实系统全局按键注册及屏幕采集尚未验证。

### Windows 全局热键注册实测

在 src-tauri 目录按需运行 `cargo run --locked --example capture_hotkey_smoke`。该示例临时使用 Ctrl+Alt+Shift+F23 和 Ctrl+Alt+Shift+F24，需要两组按键均可用。使用与截图主程序相同的 CaptureBinding 和真实 Tauri 全局快捷键插件，用独立的 Win32 RegisterHotKey 调用制造冲突并核对实际占用。未安装截图回调，不注入按键，不读写用户设置。

验证通过的行为包括重复注册同键、外部占用时保留旧键、保留同一应用其他功能的绑定、换绑后释放旧键和结束时释放测试键。占用检查返回 Windows 错误 1409。原生换绑现在拒绝并发请求，旧键注销失败时尝试撤销新键，并将错误返回前端。未人为制造注销 API 失败，未验证按键事件触发屏幕采集，未覆盖 macOS 或 Linux。

### 录屏暂停恢复与 MP4 解码

原生录屏线程、暂停按钮和控制条状态查询共享基于 Instant 的有效录制时长。控制条从 elapsedMs 恢复，用 performance.now 推进本地计时，保留旧版接口的起始时间回退。修复了控制条重新挂载时把先前暂停时间算进十分钟上限的问题。

- Rust 专项 9 项通过。模拟多次暂停，其中一次超过十分钟，确认恢复后仍按有效录制时间达到上限。合成画面通过 OpenH264 编码并封装成临时 MP4，从文件读取参数集及视频数据，成功解码 5 帧，尺寸均为 32 × 32，时间戳分别为 0、41、82、123、264 毫秒。
- Edge 加载生产构建，模拟原生返回已开始 800 秒、有效录制 4 秒且暂停。控制条保持 00:04，恢复后将页面系统时间前拨一小时，计时正常推进至 00:05，再暂停保持不变，未触发自动停止。
- pnpm verify 通过 22 组回放，Rust 测试 334 项通过，4 项忽略。此次没有抓取真实显示器画面，实际录制权限、多屏选区和真实控制条排除仍需实测。

### 显示器变化与控制条复测

录屏和滚动长截图改为按冻结帧关联的显示器标识、桌面位置及尺寸查找采集目标。去掉旧序号回退，采集前后校验目标，拒绝越界区域。Windows 使用 xcap 的选区采集接口，其他平台保留冻结帧像素尺寸核对及裁剪。滚动自动采集发现目标变化时停止追加并通知控制条，已有长图仍可完成或取消。

Rust 用例覆盖同位置更换标识、移动、分辨率变化、读取失败、负坐标、高分屏像素选区及整数溢出。336 项通过，4 项忽略。未进行实体显示器热插拔或真实桌面画面采集。系统复用相同标识及相同几何信息时，仅凭这些信息不能区分两块物理屏幕。

Edge 使用生产构建及模拟事件，按 480 × 64 窗口复测。原错误框底部为第 88 像素，修复后为第 63 像素。中英文均无重叠与截断。两个同源窗口中从设置切换英文后，下一条控制条提示正确显示英文，未扩大截图窗口的原生权限。

### Windows 真实选区与窗口排除

在 src-tauri 下执行 `cargo run --locked --example capture_pixels_smoke`。该手动示例会在主显示器中心短暂显示两个不激活的置顶测试窗口。通过 WindowFromPoint 检查四角及中心，遮挡或位置异常时跳过采集并返回失败。示例只读取背景测试窗内部 64 × 64 物理像素，不写图像文件或剪贴板。

实际 Windows 桌面验证通过。先逐像素确认白底上的黑色遮挡块恰为居中的 32 × 32，再对遮挡窗应用与截图控制条及覆盖层相同的排除函数。保持窗口存在并再次采集，4096 个像素均恢复白色。生产程序现会记录窗口句柄读取或系统排除失败。该用例使用无边框 Win32 测试窗，未验证完整 Tauri 控制条与选区边框联动、真实快捷键触发、外接显示器或其他系统。

### Windows 生产控制条与采集联动

生成 dist 后，在 src-tauri 运行 `cargo run --locked --features custom-protocol --example toolbar_smoke`。主程序和测试共用控制条构造函数、前端产物、窗口排除函数与选区采集实现。测试使用临时 WebView 目录，不保存图像。录屏状态由隔离 IPC 命令提供，未启动真实录制线程。

主显示器缩放 100% 时，隐藏窗口初始客户区为 464 × 25，显示后为 480 × 64，控制条布局完整。扩大测试白底边距后，外围遮挡检查通过。未排除时中心 48 × 16 区域的 768 个像素均能看到控制条。开启排除后，在运行、点击暂停和点击继续三种状态下，采集到的 768 个像素均为白底。每步同时检查窗口可见性、按钮状态和 IPC 暂停值。WebView2 退出仍报告 1412。

pnpm verify 通过 22 组回放及构建，Rust 格式和 Clippy 检查成功。沙箱内两项 Windows 进程测试失败，本机重跑 cargo test --locked 通过 336 项、忽略 4 项。仍需验证选区边框、真实录制线程与完整应用联动。

### Windows 贴边录屏取景框

toolbar_smoke 现同时验证主显示器左上角的 64 × 64 选区。测试在白色测试窗内采集基准，再通过生产 record_frame::show 在 Tauri 主线程创建取景框，隐藏所属窗口。核对 Win32 实际可见性、窗口左上位置与外延尺寸、WDA_EXCLUDEFROMCAPTURE 标志，并对比出现取景框前后的画面。4096 个像素全部一致，未保存画面。控制条三种状态的排除检查同时通过。

本轮使用控制条作为临时所有者，未启动完整截图覆盖层或录制线程。没有实测其他角落、外接屏幕和跨平台表现。pnpm verify 通过 22 组回放和生产构建，Rust 格式检查、全部目标及示例 Clippy 成功，cargo test --locked 通过 336 项，忽略 4 项。WebView2 退出诊断 1412 仍存在。

### 控制条驱动生产录制循环

在生产构建后从 src-tauri 运行 `cargo run --locked --features custom-protocol --example toolbar_smoke`。示例使用真实控制条和隔离的 IPC 会话，将暂停、继续和停止按钮接入与主程序共用的 RecordClock、采样循环、OpenH264 编码和 MP4 文件封装。图像输入为生成的 64 × 64 动态色块。文件只写入临时目录，桌面排除测试读取的像素不进入视频。

本轮 Windows 实测暂停时帧数保持 19，停止后文件读回 34 帧，与输入计数相等。墙钟耗时 2.335 秒，有效录制 1.351 秒，MP4 时长 1.377 秒，差约 26 毫秒。控制条与贴边取景框排除复测通过。22 组前端回放及构建通过，Rust 格式、Clippy 与 336 项测试通过，另有 4 项忽略。

尚未将主程序实际桌面帧、文件库路径和会话清理合并为一次完整实测。OpenH264 会关闭屏幕模式下不支持的编码选项，WebView2 退出诊断 1412 仍存在。

### 录屏文件完成后入库

录屏先在图库目录写入 .part 临时文件。MP4 封装并同步成功后再以不覆盖方式保存，文件名冲突时添加数字后缀，返回实际保存路径。图库扫描只展示文件。测试覆盖封装失败时无残留、同名文件内容不变，以及从生产录制循环写入到图库扫描的全过程。

Windows toolbar_smoke 使用临时目录与合成帧。控制条结束录制后，封装期间图库为空，保存后只出现一条视频，路径和类型正确。MP4 读回 33 帧，时长 1.363 秒，有效录制 1.337 秒。未使用个人图片目录，未验证主窗口刷新事件和进程突然断电时的临时文件清理。

pnpm verify 通过 22 组回放和构建。Rust 格式、Clippy 与 38 项截图专项测试通过。首次全量并发测试有两项失败，涉及 Windows 进程树清理和 Git 耗时断言。未修改断言，串行及随后默认并发复跑均为 338 项通过、4 项忽略。首次失败原因尚未确定。

### 录屏保存与主窗口自动刷新

Windows 隔离 Tauri 测试 toolbar_smoke 在隐藏主窗口打开 /screenshot，故意延迟第一次空列表返回。修复前收到保存提示后测试失败，reads=1。修复后丢弃过期列表并补读，主窗口出现唯一的 fixture.mp4 视频卡片，保存提示提供打开文件操作。并发删除同样会使在途快照失效。

本轮合成 MP4 读回 34 帧，时长 1.380 秒，有效录制 1.371 秒。暂停恢复、控制条排除和贴边 4096 像素检查通过。退出时 WebView2 仍报 1412，进程退出码 0。测试使用临时目录和生产通知函数，未打开外部播放器，未模拟实际封装超过十秒的场景。生产代码已将通知移到写入成功处，完成信号先于窗口事件发送。

### 壁纸增量同步与跨页清理

对应 Walls、Wall 两张设计稿。原生端对已有编号也会发 wallpaper-batch。修复前，在缓存详情页打开期间注入新版本，页头仍为旧标题。现按编号替换并保持卡片位置，图片地址变化会刷新预览舞台、清除旧加载与应用状态。同步期间缓存仍可浏览。

Windows 无头 Edge 载入本地生产构建，隔离模拟 IPC。wall-sync.py 验证详情标题、图片地址、当前壁纸和返回图库后的唯一性。wall-race.py 验证监听未注册完即切到 Hosts 会注销迟到的监听且不启动加载，以及慢缓存不会覆盖先到的新批次。三项通过。pnpm verify 通过 22 组回放与构建，git diff --check 通过。ZCode GLM-5.4 会话超时后由架构侧处理。未连接线上壁纸源、未更换系统壁纸，未覆盖 macOS 或 Linux。

### Hosts 冲突建议和目标一致性

对应 Hosts 和 HostAI 设计稿。三组同域名映射中，Alpha 和 Beta 都指向 127.0.0.1，Gamma 指向 192.0.2.9。修复前预览误选 Beta，修复后只建议停用 Gamma。检测与执行都按忽略大小写的域名比较，保留原始拼写。写入期间面板保持原目标，成功后自动回到有效页。

Windows 无头 Edge 1200 × 738 加载生产构建，使用隔离模拟 IPC。hosts-conflicts.py 检查预览不写入、延迟写入时锁定翻页、模拟失败后回滚重试、处理最后一页后仍能查看首条冲突，最终核对写入参数中五条记录的启用状态。通过。scripts/desktop-hosts-replay.cjs 已新增三组同地址、混合大小写和分页回归用例。pnpm verify 与 git diff --check 通过。未读写系统 Hosts，未覆盖提升权限或其他操作系统。ZCode 工单超时未产出文件，本轮由架构侧修复并补测。

### Hosts 原生读写和管理段边界

对应 Hosts 和 HostAI。原生读取原来按域名去重，导致同组同域名指向不同 IP 的映射在重新加载后消失。现按域名、IP、停用状态三项去重。界面 IPC 和 MCP 使用同一份管理段生成逻辑，保留管理段外的字节和相对顺序。缺少边界、嵌套标记会阻止更新和整体停用。写入前检查 IP、域名和分组名，防止字段换行造成文件结构损坏。

Windows 下运行 cargo test --locked api::hosts::tests，8 项通过。managed_file_round_trip_preserves_addresses_and_external_bytes 在临时文件中覆盖 BOM、混合行尾、中文分组、同域名的 IPv4 和 IPv6、停用项、重复执行整体停用。malformed_sections_cancel_both_operations 和 invalid_mapping_cannot_add_unmanaged_lines 覆盖拒绝写入的分支。管理段内部由程序重建，自定义注释不在保留范围内。没有触碰真实系统文件，没有验证 UAC、真实系统解析或其他平台。

pnpm verify 通过 22 组回放与生产构建。cargo fmt --all --check、cargo clippy --locked --all-targets、git diff --check 通过，Clippy 仍有警告。cargo test --locked 全量 341 项通过、4 项忽略。

### Hosts 隔离 Tauri 主窗口回归

Windows 上先 pnpm verify，再从 src-tauri 执行 cargo run --locked --features custom-protocol --example hosts_smoke。测试在临时 WebView2 数据目录打开隐藏的 980 × 600 窗口，加载生产 Vue 路由。通过 Tauri IPC 读写临时文件，复用生产 hosts_format.rs 和分组类型。没有注册系统文件写入、提权、联网订阅或 get_os_info 命令。旧构建未加载映射，报 Missing dual-stack。移除页面未使用的系统信息前置请求后，同一场景通过。

测试依次通过 dual-stack、conflict、ipv6-preview、resolved、reloaded、persisted target and external bytes。确认前文件未变，确认后仅注释目标行，重载后两行的启用状态正确，管理段外原文不变。按当前同域名不同 IP 的规则构造案例，双栈地址有时是有意配置，是否停用仍由用户确认。测试使用替代 IPC 文件路径，未验证系统目录权限、UAC、真实名称解析、macOS 或 Linux。WebView2 关闭时仍有 1412 日志，退出码 0。

pnpm verify 22 组回放及构建通过。cargo fmt --all --check、cargo clippy --locked --all-targets、示例 custom-protocol Clippy 和 git diff --check 通过。cargo test --locked 全量 341 项通过、4 项忽略。

### 首页与搜索摘要、29 组对照页刷新

生产构建 index-Dogi2HWA.js。助手摘要显示 Markdown 正文，隐藏表格分隔符，保留原文检索，排除系统消息。pnpm verify 通过 23 组回放与构建。亮色 1320 × 880、暗色 980 × 600 离线 Edge 各通过 16 条流程，包括按未展示的表格 IP 查找会话。Jedi-review.html 已更新，逐张解码 58 张图片，并验证原尺寸预览、Esc、键盘翻页和 390px 对照页模式切换。测试使用模拟 IPC，不能代替原生权限或跨平台验收。下一步推进会话和自动化的隔离 Tauri 验收。

### 自动化报告追问与群组草稿

对应 04、06。Windows 上使用 pnpm verify 的生产构建，在 src-tauri 执行 cargo run --locked --features custom-protocol --example automation_smoke。隐藏的 980 × 600 Tauri WebView2 窗口使用临时目录，实际页面通过离线 IPC 获得一份报告与一个群组。首次运行把 read 误报为执行请求。按原生 task_queue::op_read 契约补齐测试后，验证打开列表未标记已读、显式查看后仅对指定运行标记一次。追问出现在 /agents，正文未出现在地址栏，引用内容逐行匹配。编辑后执行后退和前进，草稿和单份引用完整保留。未观察到创建个人会话、启动助手或将问题写入群组的调用。

窗口检查 8 步通过，退出码 0，WebView2 关闭仍有 1412 日志。pnpm verify 通过 23 组回放及构建。Rust fmt、全目标及示例 Clippy 通过。cargo test --locked 全量 341 项通过、4 项忽略。未验证真实执行器、跨群组收件人隔离、操作系统通知或 macOS 和 Linux。下一步重点检查执行者不可用以及跨群组切换时的草稿与授权。

### 报告作者恢复与跨群组草稿

在 Windows 隔离 Tauri 窗口运行 automation_smoke 及追加 -- --unavailable 的恢复场景。测试使用临时项目目录、两个具有相同成员编号的模拟群组。初次缺项目目录时对照群组按托管规则无法发送，补齐临时目录后对照成立。修复前重新扫描后 engine-recovered 通过、author-rebound 失败。现原作者恢复可用时同步收件人控件，并在引用绑定有效期间将发送目标限制为原作者。用户明确改选收件人仍解除绑定。

生产构建 index-DH_W56z3.js 两条路径分别通过 14、16 步。原作者引擎不可用而另一成员可用时，强制提交表单未触发模拟执行。另一群组可以正常编辑，往返后两份草稿独立，重新扫描后只选中原作者且发送按钮可用。未实际发送，未验证真实驱动或外部授权。WebView2 关闭仍有 1412 日志。pnpm verify 23 组回放和构建、Rust fmt、Clippy、git diff --check 通过，cargo test --locked 341 项通过、4 项忽略。下一步检查个人会话授权切换。

### 个人会话授权请求隔离

画板 02。scripts/chat-agent-replay.cjs 在旧实现复现重复批准第一条请求会消费第二条。授权按钮现在绑定独立请求编号，批准与拒绝都校验队首和当前会话。停止生成立即拒绝全部待确认请求，已停止或已结束的驱动不能追加授权。队列回放覆盖两条并行请求、跨会话拒绝与批准、过期编号、取消和结束后的迟到回调。

生产构建 index-Bkw3_5uj.js。Windows Edge 离线 980 × 600、1320 × 880 两种尺寸下，approval-window.py 使用模拟卡片及 Pinia 动作观察，验证过期按钮点击、切出后 Esc 不作用、返回当前会话批准、下一条 Esc 拒绝。窗口测试检查动作编号，真实队列由单独的驱动回放验证。pnpm verify 通过 23 组回放及生产构建，git diff --check 通过。未调用真实外部工具、未验证原生授权弹窗或其他平台。下一步核对授权期间关闭或删除会话的处理。

### 个人会话执行归属与历史删除

对应 02、03。旧实现切换会话后 canSteer 仍为 true。修复后由活动会话控制插话、停止、思考动画与删除保护。其他会话显示返回入口，按回车保留草稿。正在执行（含等待授权）的会话不能删除，其他会话仍可删除。修正 Tauri delete_session 顶层 sessionId 参数，失败提示定位到对应历史记录行，重试清除。

构建 index-B769SsAS.js。Windows 隐藏 Tauri 窗口运行 cargo run --locked --features custom-protocol --example automation_smoke -- --history，使用两条内存会话，验证双击确认前不删除、拒绝后保留两行、重试只移除目标、保留选中会话，7 步通过。未访问用户数据库。WebView2 关闭仍有 1412 日志，退出码 0。Edge 模拟执行器在 980 × 600、1320 × 880 下验证切换、回车、返回、删除限制和草稿恢复。scripts/chat-agent-replay.cjs 覆盖驱动目标、授权中删除保护及执行结束后删除。

pnpm verify 23 组回放及构建、Rust fmt、Clippy、git diff --check 通过。cargo test --locked 341 通过、4 忽略。未验证真实外部执行器、原生数据库删除联动和其他平台。后续检查切换会话后原任务异常与草稿恢复位置。

### 个人会话发送失败与重试隔离

画板 01、02。旧构建在 A 会话提交后切到 B，模拟失败时 B 输入框出现 PRIVATE_DRAFT。修复后用本轮目的会话恢复草稿及错误，保留更新的草稿；新会话创建延迟返回时保持用户后来选中的会话。重新生成保留既有回答，按追加会话轮次处理，与已有持久化方式一致。跨页请求的临时提示、目录和附件约束按会话区分，暂存仅限当前聊天页面生命周期。

生产构建 index-Caccso39.js，pnpm verify 23 组回放及构建、git diff --check 通过。scripts/chat-agent-replay.cjs 新增切换期间创建会话回放。Windows Edge 隔离样例在 980 × 600 与 1320 × 880 下分别通过 session-failure.py、approval-window.py、session-owner.py，覆盖延迟失败、原会话恢复、保留较新草稿、重新生成预检失败不删回答、授权编号及插话隔离。失败注入在页面调用边界完成，未测试真实外部执行器或跨平台。后续检查聊天页面销毁再进入时跨页请求的恢复。

### 跨页草稿与截图附件归属

画板 01、02、08、09。旧构建在会话 A 加入图片后切到 B，attachment-window.py 复现 attachment leaked into B。改用 Pinia 按会话持有未发送图片、跨页请求与提示，仅驻留当前应用内存。收到 screenshot-captured 时先绑定会话，再唤醒窗口。提交只消费发起会话的附件；删除会话时同时清理其图片引用、草稿和提示，不删除图片文件。

Windows Edge 生产构建 index-B1Q_s905.js，capture-session.py 分别在 980 × 600 与 1320 × 880 下调用生产事件监听器，模拟窗口唤醒延迟后切换群聊以外的个人会话，确认图片留在原会话。通过 Pinia 注入带图片和项目目录的未提交请求，编辑后跳转工具页再返回，确认恢复编辑内容及目录、取消后原有独立草稿和附件仍在、另一会话保持独立，无创建会话、追加消息或执行器调用。未验证系统真实截图通知、进程重启恢复或其他平台。ZCode 工单超时后由架构侧补充 scripts/chat-agent-replay.cjs，验证同路径图片隔离、删除清理以及跨页发送后原会话附件保留。pnpm verify 23 组回放与生产构建、git diff --check 通过。下一步复验不同会话快速连续发起跨页请求时的顺序。

### 连续跨页请求与待确认草稿

对应 01、02、08。旧版 scripts/desktop-ask-replay.cjs 新增用例复现第一份项目请求被下一份图片请求覆盖。改为在首页和快速问答显式提交时记录来源会话，按顺序取出；等待检测前分配草稿，跨会话分别保存。同会话已有待确认内容时显示后续数量，取消当前项仅显示下一份，不自动发送。首次创建会话时空白输入区的等待项一并转入可返回的会话。

生产构建 index-CVDus-bR.js。Windows Edge 980 × 600 和 1320 × 880 各运行 handoff-window.py、handoff-single.py。用模拟检测与附件阻挡执行，连续三次点击首页发送，验证编辑后的第一份、第二份和另一会话第三份相互独立，逐项取消后恢复原输入，未调用创建、追加或启动进程接口。正向对照拦截 sendMessage，单次提交只调用一次，离开后返回未重复发送。pnpm verify 通过 23 组回放及构建，git diff --check 通过。未使用真实助手，未实测其他平台。下一步复核跨平台环境可用性和原生测试覆盖缺口。

### 2026-12-29 · Linux WebKitGTK 隔离窗口首轮

- Arch Linux WSL，GTK 3.24.52、WebKitGTK 2.54.3、Xvfb、独立 D-Bus 与临时 HOME/XDG 目录。构建使用系统 OpenSSL 3 的 pkg-config 目录、临时 libclang 18.1.1 及 GCC 16 头文件。未改系统配置、依赖锁和生产窗口。
- automation_smoke 与 hosts_smoke 现支持 Linux。隐藏窗口能展开运行记录，但打开报告后超时。保持同一断言，在虚拟显示器内映射窗口后通过。Windows 沿用隐藏窗口。复验先 pnpm build，在 src-tauri 执行 cargo build --locked --features custom-protocol --example automation_smoke --example hosts_smoke，再在上述隔离环境中用 xvfb-run -a dbus-run-session -- 启动各示例。
- 四次独立窗口均正常退出。automation_smoke 默认与 --unavailable 验证报告追问、跨组草稿、作者恢复及无意外派发，--history 验证删除失败后重试与选中会话保留。hosts_smoke 验证双栈、冲突、IPv6 预览、重载与外部修改保留。使用模拟助手与临时文件。日志位于 WSL /var/tmp/jedi-check.d8ZPFgqp/ 下的 automation_smoke*.log、hosts_smoke.log 和 unit.log。
- Linux 锁定依赖构建的测试程序在隔离环境下 333 通过、3 忽略。Windows cargo test --locked 341 通过、4 忽略。Windows fmt、Clippy 全目标及两示例 custom-protocol 检查通过，pnpm verify 通过，保留大包警告。未覆盖物理桌面、Wayland、系统授权或 macOS。下一轮优先检查主窗口与工具栏在 Linux 的平台依赖和隔离边界。
- Linux cargo clippy --locked --all-targets 通过，日志为同目录 lint.log。

### 2026-12-29 · Linux 主窗口与主题恢复

desktop_smoke 已支持 Linux。沿用上一轮临时 HOME、XDG、Xvfb 与独立 D-Bus，构建 --features custom-protocol --example desktop_smoke 后无参数启动。9 个独立进程合计通过 36 次路由与窗口尺寸检查、18 次主题检查。覆盖首页、设置、隐私、壁纸、截图、Hosts、播客和返回导航，1200×768 与 980×600 下文档宽度符合预期。主题覆盖本地回退、插件、旧值迁移、重载、故障恢复与再次冷启动。图标仅验证模拟 IPC。证据在 WSL /var/tmp/jedi-check.d8ZPFgqp/desktop_smoke.log。路由通过不代表内部控件或物理屏幕已验收。

pnpm verify、git diff --check、Windows fmt 和全目标 Clippy、双平台 desktop_smoke Clippy 通过，Windows Rust 341 通过、4 忽略。保留构建大包和 Windows 增量缓存复制提示。工具栏现有验收直接使用 DwmFlush、WindowFromPoint 和 HWND。下一步拆分可移植的录制控制与图库验证，保留 Windows 专属排除捕获断言，Linux 窗口排除和 Wayland 仍未验证。

### 2026-12-29 UTC · 录制控制与图库

toolbar_smoke 共享控制检查，Windows 保留白底采样、窗口排除和边框断言。两平台运行 cargo run --locked --features custom-protocol --example toolbar_smoke，Linux 使用上轮 Xvfb 临时环境。两端均通过 480×64 边界、暂停冻结帧数、恢复、停止、合成帧 MP4 和延迟首读后的单条图库更新。Linux 16 帧 652ms，见 /var/tmp/jedi-check.d8ZPFgqp/toolbar_smoke.log。Windows 32 帧 1.32s，三个阶段均通过工具栏排除，边缘 4096 像素不变。Windows 退出码 0，退出时 WebView2 报注销窗口类 1412，保留观察。

pnpm verify、Windows fmt / Clippy 全目标、双平台示例 Clippy 及 Windows Rust 341 通过 4 忽略。Linux Clippy 提示 gallery.rs 既有排序可简化。非 Windows 的 exclude_from_capture 为空实现，未验证真实 Linux 桌面录屏。下一步检查区域录制入口、工具栏定位与选区重叠的处理，优先用虚拟屏幕复现，另查 Wayland 能力限制。

### 2026-12-29 UTC · 录制与滚动截图控制条定位

原算法只能上下摆放，贯穿屏幕高度的窄选区会与控制条重叠。新算法在上下空间不足时尝试左右，再压缩间距。无可用位置时保留可操作的停止按钮。Linux 实测还发现 GTK 映射后原生窗口从 64 增高到 200，单看网页视口会漏检。Linux 改用相同的最小和最大尺寸约束，在录制、暂停、恢复阶段同时检查原生尺寸及位置。

Arch Linux Xvfb 两轮隔离窗口通过。左侧 128 像素全高选区，640×480 与 1280×800 显示器上控制条分别位于 (140,208) 和 (140,368)，均为 480×64。合成帧 MP4 与图库刷新通过。日志在 /var/tmp/jedi-check.d8ZPFgqp/pos-640x480.log 和 pos-1280x800.log。Linux 新增三项定位测试通过，Windows Rust 344 通过、4 忽略，fmt、Windows 全目标 Clippy、双平台示例 Clippy、pnpm verify、git diff --check 通过。

仍有边界情况。640×480 上选择半屏宽且全高时，剩余 320 像素放不下控制条，已观察到覆盖选区。未证实录入内容，非 Windows 仍无系统级捕获排除。下一轮研究无空位时可操作的停止入口及选区边框入画问题。Wayland、macOS 和物理多屏待验证。

### 2026-12-29 UTC · 非 Windows 录制边框

Linux WebKitGTK + Xvfb 使用 Overlay.vue 的录制样式和模拟计时器，在白底放置两个 240×120 选区。旧版靠顶与居中区域分别有 7457 和 3217 个像素被边框、计时器及阴影改变。改用外侧描边，计时器固定在上方并收住光晕，顶部空间少于 40 CSS 像素时仅保留独立工具栏计时。复验 1×、2× 两个区域内均为零变化，左侧外部采样分别有 240、960 像素改变，确认描边仍可见。复验脚本在本机 .zcode/implementation/record-pixels.py。pnpm verify 和 git diff --check 通过，产物 index-DyeYkCiU.js。

上述是样式隔离验证，未采集实际桌面视频，未覆盖 macOS、Wayland 或滚动截图。下一步处理剩余空间不足 480 的录制工具栏，先用 640×480 半屏选区验证紧凑模式可保留暂停、停止、计时和可访问名称，再考虑全屏无空位情形。

### 2026-12-29 UTC · 半屏录制与控制条恢复

修复非 Windows 录制在侧边空间不足 480 时遮住半屏选区的问题。可用空间不足时切到 240×64，保留时间、暂停或继续和停止，图标按钮带动态可访问名称与提示。滚动截图与 Windows 保留常规宽度。另发现再次触发截图快捷键找回录制控制条时，begin_capture 持有 session 锁调用再次取锁的 show_toolbar，已在窗口操作前释放锁。锁修复经代码检查，未实测系统快捷键恢复。

Linux Xvfb 选取左半屏全高区域。在 640×480 下工具栏位于 (332,208)，大小 240×64。在 1280×800 下位于 (652,368)，大小 480×64。三阶段均在选区外，计时和按钮名称检查、暂停继续、合成帧编码和图库刷新通过。WSL /var/tmp/jedi-check.d8ZPFgqp/compact-640x480.log、compact-1280x800.log 和 compact-suite.log 可复核。Linux 337 通过 3 忽略，Windows 345 通过 4 忽略。fmt、Windows 全目标 Clippy、双平台示例 Clippy、pnpm verify 和 git diff --check 通过，产物 index-DpBqR8Es.js。

无空白区域时仍会覆盖画面。下一轮验证找回工具栏的实际调用链，并评估全屏录制时安全可用的无悬浮窗停止方式。未验收物理桌面、Wayland、macOS。

### 2026-12-29 UTC · 找回录制工具栏

新增 Linux 专用独立测试 api::screenshot::toolbar_recovery::recover_recording_toolbar，仅在 test 与 custom-protocol 同时启用时编译。pnpm build 后在 src-tauri 运行 cargo test --locked --features custom-protocol --no-run，再在独立 HOME / XDG、640×480 Xvfb 与 D-Bus 下用 timeout 35s 包裹测试二进制，传入 recover_recording_toolbar --ignored --nocapture。测试需独立事件循环，常规套件不自动运行。

从快捷键与托盘共用的 begin_capture 进入，使用临时冻结帧与合成录制状态，走生产窗口、查询和暂停命令。首次打开后点击暂停，先隐藏再找回，再销毁并重建。三次均显示 240×64 控制条，后两次保留暂停状态，停止按钮可用。最终测试使用 WebView 回调读取 DOM，无新增 IPC。日志 /var/tmp/jedi-check.d8ZPFgqp/recovery-run.log。未注册真实系统快捷键，未录制用户桌面。Windows Rust 345 通过、4 忽略，fmt、Windows 全目标 Clippy、Linux custom-protocol 测试 Clippy 与 pnpm verify 通过。

下一步评估全屏无空位时的控制方式。截图快捷键与托盘均可唤回控制条，但启动时注册快捷键可能失败，不能无条件隐藏唯一停止入口。需要验证明确的恢复方式与录制暂停顺序，避免恢复时把控制条录入视频。

### 2026-12-29 UTC · 录制暂停期间的在途帧

在设计全屏工具栏唤回流程时，确认采集调用尚未返回就暂停并恢复，旧编码器仍会写入跨越暂停的帧。新增离线回归 discard_frame_spanning_pause_even_after_immediate_resume，用合成帧模拟同一瞬间的暂停和恢复。修复前写入 2 帧，预期仅 1 帧。现在计时器每次切换递增版本，采集返回后若版本已变则丢弃该帧。屏幕 I/O 期间不持有计时锁。原用例复测仅保留恢复后新采集的 1 帧。

Windows Rust 346 通过、4 忽略，Linux 338 通过、3 忽略。fmt、双平台 Clippy、pnpm verify 与 git diff --check 通过。Linux Xvfb 640×480 工具栏暂停、恢复、停止和图库刷新通过，合成 MP4 16 帧 655ms。日志在 WSL /var/tmp/jedi-check.d8ZPFgqp/pause-suite.log、pause-640x480.log。

全屏无空位方案仍未实现。下一步优先验证通过现有可用快捷键找回前先暂停，保留托盘后备入口。若未绑定快捷键，不能依赖隐藏操作。尚未实测物理桌面、Wayland 或 macOS。

### 2026-12-29 UTC · 紧凑录制控制条主动隐藏

紧凑录制控制条仅在已绑定截图快捷键且正在录制时提供隐藏。确认时显示恢复按键，原生端重新校验窗口、当前按键和会话状态，拒绝无绑定或过期按键。隐藏期间禁止更换截图按键。通过截图入口找回时先暂停时钟，再显示控制条，原有托盘入口可用。用户主动隐藏前或手动继续后仍可能录到控制条，未实现自动剔除全部悬浮窗。

Linux Xvfb 640×480 全屏模拟会话，测试用绑定 Ctrl+Shift+F12，未注册真实按键。通过无键和过期键拒绝、提示可见且未裁切、点击隐藏、隐藏时保持运行、拒绝换键、找回时暂停、销毁重建后仍暂停。证据见 WSL /var/tmp/jedi-check.d8ZPFgqp/recovery-run.log 与 hide-suite.log。Windows Rust 346 通过 4 忽略，Linux 338 通过 3 忽略。fmt、Windows 全目标及 Linux custom-protocol 测试 Clippy、pnpm verify 通过。产物 index-c7HmDY29.js。

未验证真实键盘事件或物理桌面录制。下一轮先核对隔离 X11 中系统按键经插件进入恢复路径的可行性，确保不会向用户桌面发送按键。Wayland、macOS 与 29 稿全量对照仍待完成。

### 2026-12-29 UTC · Linux X11 全局快捷键恢复

将原有截图快捷键插件构造提取为 capture_shortcut_plugin，应用与独立测试共用按下事件、按键匹配和异步恢复逻辑。新增 scripts/test-toolbar-xvfb.py，确认 Xvfb 进程、显示编号、临时认证文件路径与 X11 后端，并在每次发送组合键前复核进程。无 DISPLAY 时拒绝运行。测试仅使用临时 HOME/XDG、独立 D-Bus 与 Xvfb 640×480，未向用户桌面发送按键。

Linux custom-protocol 测试二进制由 xvfb-run -a dbus-run-session -- timeout 35s python scripts/test-toolbar-xvfb.py <测试二进制> 启动。实际注册 Ctrl+Shift+F12，两次 X11 合成组合键分别找回隐藏的工具栏、重建销毁的工具栏，均显示暂停且停止按钮可用。两步均无直接调用恢复函数的兜底。另跑不注册快捷键的原始测试通过。证据在 WSL /var/tmp/jedi-check.d8ZPFgqp/x11-key.log 与 recovery-run.log。Windows 346 通过 4 忽略，fmt、Windows 全目标与 Linux 测试 Clippy、pnpm verify、git diff --check 通过。

合成录制状态不能证明成片无控件。物理键盘、Wayland 和 macOS 仍未验收。下一轮回到 29 稿覆盖矩阵，复核对照页与当前产物 index-c7HmDY29.js 的差异，优先处理未完成的产品交互。

### 2026-12-29 UTC · 29 稿对照页刷新

Jedi-review.html 已更新至生产构建 index-c7HmDY29.js。Windows Edge 临时环境离线执行 16 组路由与交互，亮色 1320×880 和暗色 980×600 各通过 16 组。重新采集并校验全部 58 张画面。第 25 页补充标准 480×64、紧凑 240×64、隐藏确认、找回暂停四张独立窗口尺寸截图，验证按钮边界、取消确认、暂停状态和长组合键展示。对照页离线复验 29 项导航与标签、62 张图解码、预览与 Esc、方向键翻页、390px 三种显示模式。写回文件 SHA256 为 1328C3A59527F95D85CCDEC1E0E3E467C19AF6AA6810663F0B5E1FDBCCDA4663，与验证候选文件一致。

数据为离线样例。对照页展示同一实现的两种主题和尺寸，不能等同于 29 稿设计一致性逐项通过。下一轮优先检查首页、会话审批与搜索在窄窗的内容层级和交互差异，逐项记录设计依据与差距。物理桌面和其他平台未验证项保留。

### 2026-12-29 UTC · 01 至 03 首页、会话审批和搜索

01 的「接着上次」把十分钟前的任务显示为 01-22。原生任务队列使用 Unix 秒，会话解析和前端日期使用毫秒。统一转换计划 nextDue、运行 finishedAt 与 due，覆盖首页、搜索和项目空间。新增离线用例先复现 1798592520 与 1798592520000 的差异，再验证结束时间优先、空计划、时分与跨来源排序。

02 在个人审批页同时高亮研发群和个人会话，已将群组激活范围限定在 /agents。亮暗两轮检查均只有一个选中项。03 空查询时隐藏清除按钮，进入即聚焦，Esc 或点击清除恢复焦点，输入法组字中不自行清空。实测搜索正文内的 IP 仍能返回正确会话。

pnpm verify 与 git diff --check 通过，index-Bszni8ni.js 已同步 29 页、62 张图。Edge 离线两套尺寸各 16 组检查、原尺寸预览、键盘切页和 390px 布局通过。样例审批未执行实际写入。下一轮核对搜索与项目空间打开自动化计划的精确定位。当前只传 groupId，同组多计划会落在同一列表，需验证稳定 ID、过期目标和重复进入。

### 2026-12-29 UTC · 03、04、09 定位同组计划

搜索与项目空间原先只传群 ID，同组计划都会进入相同列表。现在将计划 ID 和群 ID 作为一次性内存入口交给自动化页。等待最新列表返回后，切换计划标签并聚焦目标标题，滚动至可见区。目标缺失或已换群时保留列表并提示，避免按同名计划替代。切换筛选后取消待定位操作，不自动执行或打开编辑器。

构建 index-Ch0OBCoE.js 通过 pnpm verify 全部 23 组回放与构建。新增回放验证重复打开相同 ID 和单次消费。Edge 离线亮色 1320×880 与暗色 980×600 各用同组 10 个同名计划验证搜索和项目空间打开 09:09 的第十条。Tab 移开后经过一次 5 秒轮询不抢回焦点。模拟点击前删除目标后，显示失效提示且无其他选中行。两端只观察到 list 和 capability，URL 为 /automation。日志见 .zcode/implementation/plan-link-{light,dark}.log。git diff --check 通过，未修改真实计划。

上一版对照页仍为 index-Bszni8ni.js。下一轮核对 04 至 06 计划编辑与报告回跳，补充计划定位状态截图并合并刷新对照页。

### 2026-12-30 UTC · 04 至 06 编辑返回与报告回跳

复现从搜索进入同组第十条计划，编辑后点击返回自动化，列表丢失目标焦点。现在进入编辑时保留原计划和原群 ID，取消后定位原记录。保存成功后按提交快照里的计划和群定位，等待列表重挂载并避让新通知。保存进行中禁用返回按钮。

Edge 亮暗两组离线实测分别从搜索和项目空间进入 09:09 同名计划。改为 07:25 后直接返回，原时间与焦点保留，Tab 移走后轮询未抢焦点。再次编辑为 10:45 后确认，模拟接口仅一次替换 p9，返回后焦点和新时间正确。验证目标删除提示。报告 Esc 返回阅读按钮，追问进入原群草稿且未启动助手。未修改实际计划。

pnpm verify 通过 23 组回放和构建，git diff --check 通过。index-6b3oRdLD.js 两套尺寸各 16 组回放通过。对照页 04、05 追加同名定位和既有计划编辑的亮暗截图，29 页 66 张图片解码、键盘预览、模式切换与窄屏检查通过。日志为 .zcode/implementation/plan-back-{light,dark}.log。下一轮检查 07 至 09 工具库、快速问答和项目空间的跨页上下文隔离。

### 2026-12-30 UTC · 07 至 09 工具、快速问答与项目绑定

离线回放复现启动恢复与用户重新绑定冲突，迟到的 C:/previous 覆盖了新选择 C:/current。工作区初始化现共享同一读取结果，用户主动绑定或解除绑定优先。首页在等待恢复之前消费本次导航意图，卸载后不再处理下一次项目入口。新增测试覆盖两处并发初始化、读取一次、重新绑定、解除和正常恢复。

构建 index-xV3UZg2I.js，pnpm verify 通过 23 组回放及构建，git diff --check 通过。离线浏览器验证六个工具入口和固定筛选、无效文件拒绝、取消慢核验、绑定重载及首页项目名称。验证关闭第一张提问卡后打开第二张并输入新问题，此时让第一张的导入图片返回，第二张仍无图片，文字保留且未创建会话或启动助手。日志在 .zcode/implementation/ 的 tools-ui-light.log、binding-ui-light.log 与 context-ui-dark.log。未访问用户目录或导入真实图片。

本轮调整涉及状态恢复，对照页仍为 index-6b3oRdLD.js。下一轮检查 10 至 12 独立设置的分类返回、执行器选择和隐私权限状态，并在视觉调整后同步对照页。

### 2026-12-30 · 10–12 设置恢复与跨页状态
- 离线延迟读取复现 loaded 提前为 true。助手偏好与工具配置各自共享在途读取，恢复结束才开放编辑，恢复期间不回写默认值。隐私页等待记忆就绪再填草稿。默认执行器统一由 Agent Hub 管理，自动选择与当前会话分开。
- scripts/settings-restore-replay.cjs 修复前断言失败，修复后通过。pnpm 10.32.1 verify 退出 0。离线 Edge 1320×880 浅色、980×600 深色通过播客进入设置、恢复默认执行器、改自动、读取及保存记忆、切换分区再检查、返回播客，无原生 Agent 启动。证据在 .zcode/implementation/settings-{verify,ui-light,ui-dark}.log。
- 尚未验证真实 Tauri 持久化与跨平台交互。下轮复核隔离运行条件与 ZCode 可用性，继续 13–14 应用与固定项。

### 2026-12-30 · 13–14 应用库与管理侧栏
- scripts/settings-restore-replay.cjs 复现双入口重复读取 desktop.app-order。现共享初始化，消除重复和过期 ID、补齐新应用，恢复时不写回。启动期间的固定和折叠动作排到恢复之后。拖放仅接受当前列表已开始的拖动，外部空文本不会移动第一行。
- pnpm 10.32.1 verify 退出 0，git diff --check 通过。离线 Edge 浅色 1320×880、深色 980×600 通过应用库取消固定、外部 drop 不改序、Home 键置顶、内部拖动、折叠、刷新后顺序与固定和折叠恢复、重置。见 .zcode/implementation/pins-ui.py、pins-ui-light.log、pins-ui-dark.log、pins-verify.log。
- 未把刷新当作进程重启。src-tauri/examples/desktop_smoke.rs 当前启动阶段只测主题与部分导航，未包含 apps/pins。下一轮在临时配置的 initial 阶段写入排序、固定和分组状态，在 dark 阶段进设置前检查，避免影响现有工具导航。Windows 与 Linux 需分别重建并跑，macOS 未验收。ZCode 未在 PATH 且无活动进程，本轮由架构侧处理并发恢复和拖放边界。对照页仍待统一更新。

### 2026-12-30 · 14 管理侧栏跨进程验收
- 扩展 src-tauri/examples/desktop_smoke.rs。每个后端均用临时目录，initial 进程进入管理侧栏，取消截图固定、上移 Hosts、折叠分组。dark 进程只打开管理页，读取四行顺序、四个固定状态、侧栏展开属性、折叠开关和文档宽度。插件路径使用新的 WebView 目录，避免浏览器缓存掩盖插件未保存。退出前有 800 ms 保存窗口，未覆盖写入瞬间断电。
- Windows 隐藏 WebView2 回退 55952 → 46636、插件 3300 → 79048；Arch WSL Xvfb/WebKitGTK 回退 2844471 → 2844623、插件 2845114 → 2845409。四组 PASS pins-saved 与 PASS pins-restored。日志为 .zcode/implementation/pins-native.log、pins-linux-native.log。Linux 使用 /var/tmp/jedi-check.d8ZPFgqp、临时 HOME/XDG、系统 OpenSSL 3 pkgconfig、临时 libclang 和 GCC 16 头文件。无系统配置修改。
- pnpm verify、git diff --check、Windows cargo fmt --all --check、cargo clippy --locked --all-targets、两端 custom-protocol 示例 Clippy 通过。Windows cargo test --locked 首次 344 过、2 失败（OpenCode 日志写入与进程树退出确认）、4 忽略。临时 XDG 路径沙箱外全量重跑 346 过、0 失败、4 忽略，两个原失败用例均通过。保留 pins-test.log 与 pins-test-isolated.log。仍有增量缓存复制、WebView2 退出注销、Vue 回放生命周期和大包警告。
- 本轮仅改验收程序与记录。Windows 隐藏窗口和 Linux 虚拟显示不证明实体屏幕、Wayland 或 macOS 交互。下一轮按 15 起检查业务页面，并用 index-BCZnWKyU.js 或更新构建重新生成对照页。

### 2026-12-30 · 15–16 壁纸图库与大图键盘路径
- 复现深色 980×600 图库末项进入详情、放大、Tab、Esc、返回后焦点丢失且滚动位置 1238 → 0。详情入口改为挂载后聚焦返回按钮。重建图库后通过稳定壁纸 ID 或当前桌面按钮恢复焦点与位置。大图使用原生模态 dialog，关闭后回到舞台。缩略图和舞台仅处理自身的 Enter / 空格，避免覆盖内部重试按钮。
- 生产构建 index-CxkMep3t.js，pnpm verify 及 git diff --check 通过。离线 Edge 深色 980×600 滚动 1238 → 1238、浅色 1320×880 滚动 506 → 506；两组均通过进入焦点、Tab / Shift+Tab、Esc、关闭、键盘重试、六种布局加载，未调用设置系统壁纸。脚本及日志在 .zcode/implementation/wall-focus.py、wall-focus-{dark,light,verify}.log。
- ZCode 在 PATH 中仍不可用，架构侧修复焦点生命周期。该测试采用模拟图片和 IPC，未验收真实系统应用壁纸与 WebKitGTK 焦点。对照页尚未同步本轮构建，下一步刷新对照页及检查 17–20 Hosts。

### 2026-12-30 · 17–20 Hosts 与 29 画板同步
- 离线复现方案预览后原索引 IP 被替换，旧确认写入一次。useHostsConflict 现在按域名与全部冲突侧的分组、地址、远程属性同步撤销过期预览，提交前检查有效预览。scripts/desktop-hosts-replay.cjs 验证过期确认、取消均零次写入，重新预览确认写一次，忙碌测试先打开预览。Edge 1200×738 模拟 IPC 验证多侧、混合大小写、拒绝、失败回滚、重试和末条冲突跳转。未改系统 Hosts，未访问真实订阅。ZCode 不在 PATH，本轮由架构侧处理确认与刷新竞争。
- pnpm verify 通过，生产 index-e1Rw7w1A.js。证据在 .zcode/implementation/hosts-confirm-verify.log、hosts-conflicts-light.log、review-{light,dark}.log。最新 Jedi-review.html 已替换并核对 SHA256 85B25AD43D678B1306F545E40B9009D3483FBD4C992D22A24D51B1228F0D7A44。离线 Edge 复验 29 画板、66 张图片、10–20 验证说明切换、方向键、Esc 与 390px 模式。图片为模拟数据生产构建，不能替代平台原生验收。
- 下一步核查 21–26 截图录屏的操作与平台差距。后续刷新对照页保留并按需更新 evidence 文案，不要重复插入说明块。

### 2026-12-30 · 21–26 截图文字草稿与失败恢复
- 原生产构建复现复制失败后 OCR 编辑框消失。现由预览页持有本张图片的临时校对稿，复制失败、重新识别失败、收起文字面板、切换标注再返回均保留内容。重新识别成功才替换，切图和退出预览清空。异步复制结果与提示计时器限于原预览和文本版本。ZCode 未在 PATH，由架构侧处理生命周期问题。
- pnpm verify 与 git diff --check 通过。index-D3fx8xxU.js 由离线 Edge 1320×880 浅色与 980×600 暗色验证上述失败和重试、切图后旧复制反馈隔离、标注画布、美化切换与撤销、问答附件移除恢复及 Esc。980×600 额外验证模拟批选取消、部分失败、只重试失败项。控制条 480×64 和 240×64 的按钮范围、确认与暂停通过。日志在 .zcode/implementation/ocr-draft-{light,dark,verify}.log、shot-batch-dark.log、review-{light,dark}.log、bar-light.log。
- 已重新生成 Jedi-review.html，SHA256 FFA56AB8A33CA4931D3CD03FE3F4EF345A20570C42BD72CB5CAC7EF9377DE018。29 画板、66 图、10–26 说明与窄屏切换复验通过。此次模拟 IPC，没有操作真实剪贴板或用户文件，未验证系统 OCR 引擎、实机录屏成片及 macOS。下一步检查 27–29 播客状态恢复与摘要入口，保留原生平台差距。

### 2026-12-30 · 27–29 播客与 06 摘要
- ZCode 当前在 Windows 与 Arch WSL 均不在 PATH。架构侧复现稍后听并发读取提前返回、关闭 RSS 弹窗后仍发起延迟请求。四个书签入口等待同一份数据恢复，按稳定键去重并立即排入顺序写入队列。新增 scripts/podcast-later-replay.cjs 覆盖并发读取、重新加载与换址。预览计时器跟随地址、模式和弹窗生命周期清理，手动预览先取消延迟任务。已经发出的请求不在取消范围。
- index-Cfn5NycB.js 通过 pnpm verify（25 组回放），包含独立续播位置与历史。Edge 离线浅色 1320×880、深色 980×600 验证同名同音频不同 ID 的书签、重载、播放 prepare 与移除，单集问答只预填对应简介，缺简介时禁用。关闭弹窗、切换 OPML、地址改无效时均零次延迟请求，有效地址一次。证据在 .zcode/implementation/pod-feed-verify.log、pod-feed-{light,dark}.log、pod-identity-{light,dark}.log。
- 同构建更新 Jedi-review.html 并核对 SHA256 2AF508B89E5BC407B13CB6151CAF469CB74E6C28C4F5619D4502B8CC0DAB2724。29 个画板均有说明，66 张图片解码、方向键、预览、Esc 与 390px 模式通过。订阅和音频使用模拟数据，不证明真实 RSS、原生 OPML 文件选择或音频转写。立即排队不保证突然断电时已落盘。
- 下一步按平台核对剩余原生差距，优先隔离 Tauri 书签跨进程与录屏成片。Arch WSL 检测到 Xvfb，未发现 weston、cage、sway 或 wayland-info，Wayland、macOS 和物理桌面仍未验收。

### 2026-12-30 · 27 稍后听跨进程恢复
- desktop_smoke.rs 的离线 IPC 返回同名同音频、不同稳定 ID 的两集样本。生产构建 index-Cfn5NycB.js 通过真实界面按钮添加第二集。新进程必须只选中第二集，点击移除，再开第三进程必须均未选中。分别核对 localStorage 和临时 settings.json 内容，插件阶段使用不同 WebView 数据目录。未连接真实订阅或播放真实音频。
- 四组各三次独立启动均通过。Windows 隐藏 WebView2 回退 53476 → 77168 → 28420，插件 32064 → 103804 → 84660。Arch Linux WSL Xvfb 回退 2938900 → 2939130 → 2939414，插件 2939525 → 2939904 → 2940016。见 .zcode/implementation/bookmarks-native.log 和 bookmarks-linux-native.log。
- pnpm verify 25 组回放、git diff --check、Windows Rust fmt、全目标 Clippy、两端示例 custom-protocol Clippy 通过。临时 XDG 目录的 Windows cargo test --locked 346 过、4 忽略。保留增量缓存复制、WebView2 注销和大包警告。对照页更新第 27 项说明，29 画板与 66 图复验通过，SHA256 8297864B72947400A19FA0BD1B94FF5652277E81EA541831B9652AB834BA2A44。
- 本轮架构侧扩展验收，未改生产逻辑。ZCode 未在 PATH。下一步核查隔离 X11 环境录屏成片与控制条是否入画。macOS、Wayland、物理桌面仍未验收。

### 2026-12-30 · 25 X11 虚拟桌面录制与像素验收
- 复现 twm 首次映射将紧凑控制条放到 (32,32)，覆盖左半屏选区。Linux 生产与验收共用 toolbar_window::show_at，映射后重新应用目标位置。实测控制条为 (332,208) 240×64，选区 (0,0) 320×480。默认合成输入仍保留，新增可选的生产 CaptureTarget + 编码器 + 图库 + FFmpeg 解码路径。
- 构建 dist 和 Linux cargo build --locked --features custom-protocol --example toolbar_smoke 后，运行 bash scripts/screenshot-rig/xvfb-video.sh <toolbar_smoke绝对路径> [twm绝对路径]。使用私有 640×480 Xvfb 和临时 HOME，绿色根窗口，禁止 Wayland。一次无窗口管理器、三次 twm 的 .zcode/implementation/xvfb-{bare,video,wm2,wm3}.log 均通过。每次捕获 16 帧，暂停使正在读取的一帧失效，新增编码进度回调在接收后计数，MP4 样本与解码帧均为 15。每帧全部像素通过绿色阈值检查。片长 658–660 ms，暂停期间帧数不变，图库发布后仅一条视频。测试结束后临时视频由临时目录释放。
- Windows Rust fmt、全目标与示例 Clippy、cargo test --locked 346 通过 4 忽略。Linux custom-protocol 全目标 Clippy 通过并保留历史警告，toolbar_smoke 单测 18 通过。pnpm verify 25 组、git diff --check 通过。对照页第 25 项更新，29 项和 66 图验证通过，SHA256 8100C93AA4920B847F9511F503C52E7527993E6B93A1BA918A4CCA34FB00F43D。
- ZCode 未在 PATH，由架构侧定位窗口管理器与帧时序问题。本次使用真实虚拟屏幕像素与生产编解码链路，测试会话独立，未走完整框选入口。未验证控制条无外部空间时的全屏成片、物理桌面、Wayland、macOS。下一步优先检查全屏隐藏和找回路径是否在成片留痕。

### 2026-12-30 · 25 X11 全屏实录与快捷键恢复
- main，未发现运行中的 ZCode，命令仍不在 PATH。架构侧复现全屏下 34 帧中 13 帧出现非绿色像素，twm 下隐藏后输入焦点为 None 导致恢复键失效。Linux XDG_SESSION_TYPE=x11 且选区为整屏且已注册截图快捷键时，录制先暂停，隐藏选区覆盖层。控制条明确提供「隐藏并录制」，二次确认并核实窗口已隐藏后才启动计时。按原快捷键先暂停再显示控制条，防止旧帧混入。此模式锁定恢复键，未开始时停止返回 null，不发布空视频。Linux 录屏条不主动抢焦点，长截图保持原键盘交互。无恢复键仍保留可见停止入口，可能入画。
- 生产构建 index-bvgHpmU3.js。Linux 测试二进制由 cargo test --locked --features custom-protocol --bin Jedi --no-run 生成。bash scripts/screenshot-rig/xvfb-video.sh --fullscreen <测试二进制> [twm路径]。使用临时 HOME、私有 640×480 Xvfb 纯绿背景与测试选区会话，调用正式 start/stop、实际 X11 鼠标确认和 Ctrl+Shift+F12 两次，分别找回隐藏与销毁的窗口。无 WM 和 twm 两次各 15 帧，FFmpeg 解码每帧全绿。JEDI_TEST_CANCEL_BEFORE_START=1 验证取消无 MP4。原模拟快捷键恢复测试和区域录屏复验通过。证据在 .zcode/implementation/full-{run,click,click-wm,cancel,legacy,region}.log，run 是修复前基线。
- Windows fmt、全目标及示例 Clippy、Rust 346 过 4 忽略、Linux custom-protocol 全目标 Clippy、pnpm verify 25 组、git diff --check 通过。保留历史警告。中英文 240×64 离线控制条无溢出。对照页第 25 项新增四图，29 页 70 图复验通过，SHA256 A51BD979ED0C26B6CBB666C387D5CC48E55D6BC05D8973C571C1FDF768B116C6。
- 此次用测试会话提供显示器与选区，未走真实框选覆盖窗。下一步补齐覆盖窗框选至成片路径、检查无恢复键和近全屏边界。物理桌面、Wayland、macOS 未验收。后续生成对照页执行 extra-bars.py 后需保留四张全屏控制条图。

### 画板 25 · Linux 覆盖窗进入录屏

在 640×480 私有 Xvfb 上，覆盖窗全选后录制按钮中心原为 (606,569)，输入保护拒绝越界点击。Linux 建窗时按屏幕缩放指定逻辑尺寸并锁定 GTK 尺寸范围。新增 JEDI_TEST_OVERLAY=full 回归，从真实截图、覆盖窗解码、尺寸校验、Ctrl+A 和按钮点击进入录屏。

无窗口管理器与 twm 分别在 (446,449)、(448,451) 成功点击，确认隐藏、快捷键恢复隐藏及已销毁控制条均通过。两次各解码 29 帧，均为纯绿背景。证据见 .zcode/implementation/overlay-full.log 和 overlay-wm.log。pnpm verify、Windows fmt、双端 Clippy 通过（有警告），Windows cargo test 346 通过、4 忽略。对照页 29 画板、70 图片、键盘与 390px 布局检查通过。

下一步检查 twm 两像素位置差、近全屏框选时控制条重叠和高缩放。未覆盖物理桌面、Wayland 与 macOS。

### 画板 25 · 近全屏录制

修复前 620×460 拖选进入录屏后等待暂停状态超时。现使用同一份控制条布局计算重叠，Linux X11 已注册恢复快捷键且控制条进入选区时，先暂停再确认隐藏。加入边界贴合和 1.5 倍缩放单测。无恢复键时保留可见停止入口。

隔离 Xvfb 实际拖选，ffprobe 校验尺寸。624×464 在有无 twm 时均逐帧通过，640×480 全选回归通过。620×460 操作、恢复、尺寸、编码前逐像素 RGB 和 YUV 均通过，但首帧右下角 2×2 色差超标，29 帧均未通过解码颜色检查。保持原判据，未调整生产编码参数。下一步用独立编解码测试区分宏块边缘填充与压缩量化影响。日志位于 .zcode/implementation 下 near-before、near、aligned、aligned-wm、overlay-full 对应的 .log 文件。

pnpm verify、Windows fmt、Windows 与 Linux Clippy 通过（有警告），Windows Rust 347 通过、4 忽略。对照页 29 张画板与 70 张图片检查通过。高缩放、物理桌面、Wayland、macOS 尚未完成实测。

### 画板 25 · 非整块选区边缘色差复验

独立 OpenH264 直接编解码复现 620×460 纯绿帧右下角偏色，排除 MP4 封装。编码前将选区内最后一列和最后一行延展至 16 像素块边界，用 H.264 Baseline SPS 裁剪回原尺寸。保留码率、量化设置和逐像素检查阈值。新增离线测试覆盖 64 种偶数余数组合，与原生编码器的 SPS 逐字节比较，并校验延展只使用选区内部像素。

Xvfb 真实拖选 620×460 在无窗口管理器和 twm 下均通过 ffprobe 和逐帧解码。624×464 与 640×480 回归通过。证据见 .zcode/implementation 下 near、near-wm、aligned、overlay-full、edge-unit 日志。pnpm verify、Windows fmt、两端 Clippy 通过（仍有既有警告）。Windows Rust 349 通过、4 忽略，随后按 Clippy 建议将整除判断换成 is_multiple_of，已重跑两端 Clippy 和 Linux 边缘测试。对照页 29 画板、70 图片通过。高缩放、真实桌面、Wayland、macOS 和长时间高分辨率录屏性能待验。

### 画板 25 · Linux X11 200% 缩放与窗口原点

GDK_SCALE=2 时原本 640×480 的覆盖窗变为 1280×960。现按 Tauri 对应屏幕的实际缩放计算 GTK 窗口与控制条尺寸，固定覆盖窗以免拖边拦截选区操作。twm 还会引入 (2,2) 偏移，首次映射后重新定位一次。测试使用 WebView 的 devicePixelRatio 点击，校验实际选区原点及宽高，再核验 MP4 尺寸和逐帧颜色。

100% 与 200% 有无 twm 均通过 (10,10,620,460)，200% 还通过 (8,8,624,464) 和 (0,0,640,480)。证据见 .zcode/implementation 的 dpi、dpi-wm、dpi-repeat、dpi-aligned、dpi-full、near、near-wm 日志。pnpm verify、Windows fmt、双端 Clippy 通过（有警告），Windows Rust 349 通过、4 忽略。对照页 29 画板、70 图通过。

边界：回归等待内容原点就位后才发送鼠标事件。窗口刚出现即拖选时曾得到 (8,8,622,462)，下轮需要在生产路径消除定位期间的输入竞争，并重测即时拖拽。分数缩放、混合多屏、Wayland、物理桌面、macOS 待验。

### 画板 25 · X11 初次显示即拖选

上一轮窗口显示后纠正位置会改变拖选中的相对坐标。Linux 直接引用锁文件已有的 gtk 0.18，仅 X11 截图覆盖窗在显示前设置 override_redirect，避免窗口管理器添加边框后再移动。移除测试中等待原点归位的步骤，每 1ms 检查可见性，首次可见即发出选择指令并断言原点，点击录制前再次验证位置。

隔离 Xvfb 640×480，100% 和 200% 缩放、有无 twm、拖选与 Ctrl+A 共 8 组通过。四次拖选均录制 (10,10,620,460)，全选四次均录制 (0,0,640,480)。验证隐藏及销毁控制条后的快捷键恢复、视频尺寸与逐帧颜色。证据为 .zcode/implementation/now-{near,nearwm,dpi,dpiwm,ovrun,ovwm,dpifull,fullwm}.log。前端 verify、Windows fmt、两端 Clippy 通过（有既有警告），Windows Rust 349 通过、4 忽略。对照页 29 画板和 70 图片检查通过。未覆盖其他窗口管理器的前台焦点、分数缩放、混合多屏、Wayland、物理桌面和 macOS。

### 画板 22、23 · 标注和美化导出

修复前在离线 Edge 编辑器绘制矩形并选中后，保存的 PNG 与干净画布不一致。保存与复制改为在独立画布同步绘制已提交的内容，排除选区虚线和绘制中的临时笔画。切换工具时刷新选框。原生保存先校验 PNG，写入同目录随机临时文件，完成后以 persist_noclobber 发布副本，避免同毫秒覆盖和图库读取半成品。

构建 index-TuME9eyx.js。1600×1000 标注导出与未显示选框的画布逐字节一致，模拟剪贴板的 PNG 也一致。模拟保存失败后继续编辑，1728×1128 美化导出与预览一致。将该 410988 字节数据 URL 通过 JEDI_TEST_STYLED_DATA_URL_FILE 传给 Windows 和 Linux 的 styled_copies 测试，在临时目录原生保存并校验文件内容，同时验证重复导出与非法输入。前后端通过样本交接，未覆盖完整 Tauri IPC、真实图库刷新或系统剪贴板。证据见 .zcode/implementation/beauty-copy.py、beauty-fixture.log、beauty-windows-test.log。

pnpm verify、Windows fmt、双端 Clippy 通过（有既有警告）。Windows Rust 350 通过、4 忽略。已刷新对照页 29 张画板、70 张图片，亮暗主题、键盘与 390px 布局检查通过。后续核验 Tauri 完整保存链路及切图期间异步保存的归属。

### 画板 22、23 · 保存期间继续编辑和 Tauri 导出

旧版保存一处标注后继续画第二处，首个请求完成时编辑器关闭且草稿为空。现在比对编辑器加载版本、图片路径、模式与导出时的草稿内容，编辑中或有新笔画时保留现场，图库由原生保存事件刷新。离线 Edge 复验确认第二处标注保留，切换后两张图的草稿分别为 2 和 1 项，正常保存仅清理当前图。另复验模拟复制和选框排除。回放见 .zcode/implementation/beauty-delay.py 和 beauty-copy.py。

新增 Linux Xvfb 独立测试。构建前端后在 src-tauri 下运行 cargo test --locked --features custom-protocol --bin Jedi --no-run，再从仓库根目录运行 bash scripts/screenshot-rig/xvfb-styled.sh 加输出的测试二进制路径。脚本仅使用新建临时 HOME。真实 WebKitGTK 点击图库、美化、导出，调用 list_screenshots、read_image_data_url 和 screenshot_save_styled。320×180 原图逐字节保留，副本 448×308，中心 RGBA 为 (12,170,58,255)，编辑器关闭，图库两项。日志 .zcode/implementation/styled-xvfb.log。Windows 及 macOS 未运行该原生窗口流程。

构建 index-DpFAbpZF.js。pnpm verify、Windows fmt、Windows 和 Linux Clippy 通过（有既有警告），Windows Rust 350 通过、4 忽略。刷新对照页 29 张画板与 70 图片并通过键盘、预览和窄屏复验。脚本首次因 CRLF 在仓库根产生的测试目录已移入 .zcode/implementation/styled-crlf，现通过 Git 属性固定 LF，切换目录失败立即退出，复测通过。

### 画板 23 · Windows WebView2 原生导出

Windows 独立运行 cargo test --locked --offline --features custom-protocol --bin Jedi styled_export_round_trip -- --ignored --nocapture。隐藏 WebView2 使用独立数据目录，测试构建为当前和旧版图库注入临时路径，避免访问 Windows 已知文件夹中的个人图片。生产版本的路径解析未改。Linux Xvfb 同步复测，使用隔离 HOME 和实际 XDG 图片目录。

两端均从真实图库页面点击美化和导出，源图 320×180 逐字节保留，输出 448×308，中心像素 RGBA (12,170,58,255)，编辑器关闭且图库显示两项。证据为 .zcode/implementation/styled-webview2.log 和 styled-xvfb.log。未验证 Windows 系统图片目录配置、可见窗口物理输入、macOS。

构建 index-DpFAbpZF.js，pnpm verify、Windows fmt、双端 Clippy 通过（有既有警告），Windows 全量 Rust 350 通过、4 忽略。对照页 29 画板、70 图片、导航及窄屏检查通过。下一项为画板 24 的原生 OCR 文本校对流程，已确认现有引擎测试使用离线英文样图。

### 画板 24 · 原生 OCR 与校对

Windows 隐藏 WebView2 和 Linux Xvfb WebKitGTK 均在独立 Tauri 窗口使用实际 RustO PP-OCRv6 Tiny。打开离线 ocr-english.png，断言识别结果包含 JEDI 和 12345。输入 JEDI corrected 54321，收起并重开面板后仍为校对内容，切换到纯色图后重新识别为空。未调用系统剪贴板。图库与识别共用当前及旧版目录定位，继续执行原有 PNG 规范路径和大小检查，识别不会创建目录。

Cargo 的 deps 目录不具有应用资源布局。首次运行两端均正确显示模型不可用。测试将构建产物中的 det.rten、rec.rten、dict.txt 与测试程序按各自平台目录摆入临时目录后再运行，使用正式资源解析逻辑。未验安装包和 macOS。Windows 在 src-tauri 运行 cargo test --locked --offline --features custom-protocol --bin Jedi ocr_review_round_trip -- --ignored --nocapture。Linux 按画板 23 的脚本在二进制路径之后加 ocr。日志见 .zcode/implementation/ocr-webview2.log 和 ocr-xvfb.log。

两端美化导出复测通过。构建 index-DpFAbpZF.js，pnpm verify、Windows fmt、双端 Clippy 通过（保留既有警告），Windows Rust 350 通过、4 忽略。对照页更新第 24 项，29 画板、70 图片、键盘与窄屏检查通过。

### 画板 24、26 · 校对文字复制与截图问答

扩展 ocr_review_round_trip 原生测试。Linux 先校验 Xvfb 进程、显示编号、Xauthority、X11 后端和隔离 HOME，使用正式剪贴板插件复制后通过 GTK 独立读取，确认得到 JEDI corrected 54321。Windows 跳过剪贴板操作，临时测试窗口仅额外允许读取生成的 Jedi_text.png 供资源协议预览。未修改发布版权限。

Windows 隐藏 WebView2 和 Linux WebKitGTK 均从 OCR 校对面板进入问答。初始问题为空，发送禁用。输入问题后移除并恢复图片，取消并重选文字摘录，校验图片可解码、摘录与问题一致、发送可用。通过 DOM 键盘事件触发 Escape，关闭问答后原校对内容保留，可继续切图识别。未实际发送消息，未验证物理键盘、Windows 系统剪贴板和 macOS。证据为 .zcode/implementation/ocr-xvfb.log、ocr-webview2.log，沿用画板 24 的复验命令。

Linux 美化导出回归通过。pnpm verify、Windows fmt、两端 Clippy 通过（仍有警告），Windows Rust 350 通过、4 忽略。构建 index-DpFAbpZF.js，对照页 29 画板与 70 图片检查通过。

### 画板 24 · Windows 系统剪贴板

原生测试 ocr_review_round_trip 在 Windows 上补齐复制步骤。剪贴板属于窗口站，所以父进程（Cargo 测试进程，留在 WinSta0）用 CreateWindowStationW 以空名建立按登录会话命名的非交互窗口站和 Default 桌面，再以 CreateProcessW 的 lpDesktop 显式指向该站启动 runner。两点实测结论：具名建站一律被拒绝（错误 5），只有空名可用；子进程不会继承 SetProcessWindowStation 切换后的窗口站，必须写进 lpDesktop，首次按继承实现的运行 WebView2 报 0x80070057。

runner 内 WebView2 正常加载页面并识别出 JEDI 和 12345。复制后由独立的 Win32 GetClipboardData(CF_UNICODETEXT) 回读到 JEDI corrected 54321，问答附件切换与 Esc 回归通过。父进程在子进程前后读取 WinSta0 的 GetClipboardSequenceNumber 均为 1965，外部 PowerShell 观测一致，用户剪贴板未被写入。非交互窗口站里 run_return 在退出请求后不返回，浏览器进程继续存活；结果确立后 10 秒由看门狗以退出码结束。该现象只出现在隔离环境，WinSta0 下 25 秒左右正常退出。

在 src-tauri 运行 cargo test --locked --offline --features custom-protocol --bin Jedi ocr_review_round_trip -- --ignored --nocapture。Linux 同一构建的 GTK 回读与 ocr-ok、美化导出均通过。证据为 .zcode/implementation 下 zc-winsta-matrix.log、zc-winsta-probe.log、zc-inherit-probe.log、zc-ocr-webview2.log、zc-clipboard-win-seq.log、zc-ocr-xvfb.log、zc-styled-xvfb.log。未验证物理可见窗口和 macOS。

### 画板 24 · 安装包资源布局

pnpm tauri build --debug --bundles nsis 以 --config 关闭 createUpdaterArtifacts，不生成 updater 产物，不涉及签名。产物 target/debug/bundle/nsis/Jedi_0.11.1_x64-setup.exe 用 7-Zip 解到新建临时目录，包含 Jedi.exe、ocr 下三个模型文件和 licenses/rusto-model-MIT.txt。三个模型的 SHA256 与 node_modules/@rustors/model-ppocrv6-tiny/models 及 target/debug/ocr 一致，许可证文件一致。自定义 NSIS 模板以 SetOutPath $INSTDIR 加 File /oname 写入，与 Windows 下 resource_dir 取 exe 目录相符。前端构建哈希保持 index-DpFAbpZF.js。

证据为 zc-nsis-debug-build.log、zc-nsis-extract.log、zc-nsis-hashes.log。未运行安装程序，未验证升级、卸载和 WebView2 引导下载。

### 画板 25 · X11 字体 DPI 下的控制条

GDK_DPI_SCALE=1.5（GTK 1 倍、字体 1.5 倍）下全屏录制复现失败：控制条视口只有 160×42，确认按钮超出窗口，隐藏确认的布局检查超时。原因是 tao 按 GTK 整数缩放建窗，而 WebKitGTK 的 devicePixelRatio 等于 GTK 缩放乘以字体 DPI，固定 CSS 尺寸的控制条被整体缩小。GDK_SCALE=2 两者一致，此前未暴露。修复前证据见 zc-fractional-1.5-bare.log 与 zc-fractional-1.5-wm.log。

MonitorFrame 新增 web_scale，记录每 CSS 像素对应的定位单位。Linux 在 GTK 线程读取 gdk::Screen::resolution()/96（1.5 倍时为 144；gtk-xft-dpi 仍是 96×1024，不可用）乘以窗口系统缩放，控制条的紧凑判定、定位和窗口尺寸都按它换算。Windows 和 macOS 该值与窗口缩放相同。toolbar_window::builder 接受 CSS 像素到逻辑单位的比例，toolbar_smoke 示例传 1。

640×480 Xvfb 上 11 组通过：GTK 1 倍、2 倍、字体 1.25、1.5、2 倍加 0.75（DPR 1.5）、2 倍加 1.5（DPR 3）各全选一次，1.5 倍另有近全屏 620×460 和贴合 624×464，合成会话路径 1 倍、2 倍和 1.5 倍。控制条 CSS 视口均为 240×64，原生尺寸等于 240 乘 DPR，ffprobe 尺寸正确且逐帧纯绿。此前验证过的 100%、200%、有无 twm、拖选与全选 7 组复测通过。recover_recording_toolbar 改为从页面读取 innerWidth、innerHeight 和 devicePixelRatio 并核对原生尺寸；布局超时打印各元素矩形；按钮改查标签包围盒是否在边框盒内，因为 1.25 倍下字形按设备像素取整会让 scrollWidth 比 clientWidth 大 1，文字并未被裁切。合成会话夹具的 web_scale 随 GDK_DPI_SCALE 取值。

证据为 .zcode/implementation 下 zc-dpi1 开头的日志和 zc-linux-regress.log。Wayland、物理桌面、混合多屏和 macOS 仍待验。

### 2026-12-30 · 本轮检查汇总

pnpm 10.32.1 verify 通过 25 组回放与生产构建，产物 index-DpFAbpZF.js。cargo fmt --all --check 通过。Windows clippy --locked --all-targets 通过，38 条均为既有警告；Linux custom-protocol 全目标 clippy 通过，37 条既有警告。Windows cargo test --locked 350 通过、4 忽略；Linux 342 通过、3 忽略。Windows 与 Linux 的 toolbar_smoke 示例均通过：Windows 控制条三阶段排除 768/768 像素、33 帧 1.321 秒、取景框边缘 4096 像素不变；Linux 控制条位于选区外 240×64、暂停冻结帧数、15 帧 659 毫秒、图库刷新。WebView2 退出时仍报 1412。

日志为 .zcode/implementation 下 zc-final-verify.log、zc-clippy-windows.log、zc-test-windows.log、zc-smoke-webview2.log、zc-smoke-xvfb.log 和 WSL /var/tmp/jedi-check.d8ZPFgqp 下 zc-clippy-linux.log、zc-test-linux.log。本轮未改前端代码，对照页只更新 24、25 的说明，离线 Edge 复验 29 页、70 图、键盘预览和 390px 布局通过，写回 SHA256 8D8DD17557F22EF915703DE9E436261DDD28A0A0D8FDDEC0E043B105264B8C52。本机无 macOS，Wayland 合成器仍未安装，物理桌面与真实安装程序未实测。本轮由 ZCode 接续 Codex 会话直接实现并验收，接续记录来自本地 rollout 文件。下一轮可考虑安装 Weston 补 Wayland，或在隔离系统上走真实安装与卸载。

### 2026-12-31 · UI/UX 验收

以 v0.12.0 的生产构建在隔离的离线 Edge 中审查，不接入真实数据。主矩阵 30 个状态乘以亮/暗和 1320×880/980×600 四种组合，补充 17 个次级状态（设置其余标签、建群弹窗、Hosts 新建分组与映射、选择模式、无订阅、无搜索结果等）。目检亮色 42 张、暗色 38 张截图，并与 29 张设计稿并排比对。脚本检查文字裁切、横向溢出、小于 24 像素的点击目标、无可访问名称的控件、文字对比度和键盘焦点指示。

结论：四种组合均无横向溢出；暗色主题文字对比度全部达标；焦点候选经真实 Tab 核实为父容器指示、1 像素边框或禁用控件，没有缺失焦点的可用控件。实现与设计稿的主要差异是设置侧栏保留应用入口（设计即如此）、执行详情默认收起、播放页增加音量，均属已定方案。

修复 12 处，均在本地工作区，未提交、未发布。对话 Markdown 表头在两套主题下不可见（颜色取了面板背景 token）。标题栏主题切换按钮和设置高级页的 Hosts 路径框没有可访问名称。自动化计划编辑器的执行成员下拉在未选群组时显示无关的长提示并被硬裁，改为先提示选择群组，原生 select 补省略号。暗色主题 Vuetify 在组件根节点重新生成的 surface-bright 偏紫，开关关闭态滑块改为中性色。美化面板的导出按钮沿用 Vuetify 的白色 on-primary，暗色下与浅蓝底只有 2.85:1，改用主题 token；该面板 9 到 11 像素的标签提到 11 到 12 像素。授权卡的拒绝按钮在暗色警告底上边框不可见，改用 border-strong。截图库主按钮内的快捷键小片白字只有 3.02:1，改为压暗；截图速览的日期栏 8.5 像素提到 10 像素；侧栏会话名补 title；缩略图滑杆补 title。

未修改、待设计决策：亮色主题强调色 #3574f0 对白底和白字对蓝底均为 4.28:1，差 0.22 未达 AA，微调到 #3170ec 即可达标，但旧色值还散落在 settings.css、录屏工具条和十余处播客组件的回退值里，需要整体决定；侧栏与设置选中项、模式按钮、筛选片使用强调色文字压浅蓝底，为 3.4 到 3.8:1；成功色和危险色对白底 4.41 和 4.43:1，语义标签压同色浅底为 3.8 到 4.2:1；Agents 群组页和美化面板有较多 10 到 11 像素的次要文字；标题栏图标按钮 22×22，按间距例外可接受。

证据为 .zcode/implementation 下 ui-audit 的 results-all.json、results-extra.json、results-after.json 与 report 开头的汇总、review-refresh 与 ui-audit/after 下的截图、review-crops 下的设计稿对照图，以及 ui-audit/verify-final.log。pnpm 10.32.1 verify 通过。验证环境是 headless Edge，未覆盖物理桌面、WebView2 真机字体渲染、macOS 与 Wayland。

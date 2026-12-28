# 测试

跑原生 Cargo 检查，看它们平时的输出。测试用的是真正编译出来的 CLI 和夹具进程，配临时工作目录和模拟的守护进程对端；占端点的那些套件跑在用户真实的守护进程槽位上（见下文）。要用二进制夹具的测试在测试时用 Python 3 标准库现场生成；不需要自定义运行器，也不需要证据服务，`cargo build`、`cargo clippy`、`cargo doc` 和正常的固件构建都不依赖 Python。产品行为和发布目标不变。

## 前置条件和宿主范围

- 原生 Rust 工具链：`cargo`、`rustc`、rustfmt 和 clippy，满足包的工具链最低版本。
- 被测那一类的原生宿主。交叉编译只是补充，不等于在另一个宿主上执行。
- Python 3 标准库，只用来生成夹具：测试用的控制链路向量和规范 `plugin.pkg` 由 `scripts/generate-control-link-fixtures.py --write <dir>` 和 `scripts/generate-plugin-package-fixtures.py --write <dir>` 生成，`hand-test-support` 在每个测试进程里按需跑一次，输出到工作区之外的临时目录。解释器依次找 `python3`、`python`，再找 Windows 的 `py -3`；找不到就让用夹具的测试失败，并报出需要 Python 3，而不是跳过。`cargo build`、`cargo clippy`、`cargo doc` 和正常的固件构建不调用任何生成器，不需要 Python。
- daemon crate 的测试会在临时目录下的临时目录里绑 Unix socket，所以在 Linux 上跑 daemon crate 的测试时要设 `TMPDIR=/tmp`，让路径不超过平台上限；`hand` 套件的端点在真实状态目录里，不需要这个设置。
- Windows 控制台测试用 ConPTY，以及通过 `SystemRoot`/`System32` 找到的内置 `cmd.exe`。支持的 Windows 最低版本是 Windows 10 1809。不需要实体板卡、串口或手动按键。
- 沙箱清理在任何宿主上都不需要列进程的工具：macOS 和 Linux 用同样的直接进程能力和精确的锁探测，不查 `lsof`、`ps` 或 `/proc`。

门禁和生命周期保证的改动必须在原生 Windows/Linux 上检查。生命周期验收在本地完成，不依赖 CI 保护和激活前置条件；它在 macOS 上的原生执行是补充，做不了就保持未验证。烧录保证仍然要求原生 Windows/Linux/macOS 检查。必需的宿主不能用目标平台的 lint 或延期来替代。产品的 macOS 支持不变。

## 直接用 Cargo 验证

在仓库根目录依次跑：

```text
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps --document-private-items
```

在 Linux 上，跑 daemon crate 测试的命令要设 `TMPDIR=/tmp`，包括整个 workspace 的那次，因为它的 socket 绑在临时目录上；只跑 `hand` crate 的单个套件不用设。开发时常用的单项检查：

```text
cargo test -p hand-test-support --lib
cargo test -p hand --test download_tools
cargo test -p hand --test process_lifecycle
cargo test -p hand --tests
```

在原生 Windows 上，平台相关的单个套件可以直接跑：

```text
cargo test -p hand --test windows_daemon --test windows_attach --test windows_console --test windows_device
```

不需要控制台严格性变量，也不需要额外的验证器。`--nocapture` 只是诊断时可选，不是验收流程。失败、被中断或没跑完的检查不算通过。没有整个 workspace 的看门狗：生命周期测试框架只给它自己发起的操作设上限，不管任意测试代码或被外部中止的测试进程。

用普通文字或正常的命令输出说明测的是哪个 checkout、哪个宿主、跑了什么命令、结果如何。没执行过的就是未验证。实现输入变了，就重跑受影响的检查，不要把之前那次运行说成是对新输入的执行。不要求固定的报告格式、快照仪式、输入摘要、日志哈希、清单或外部证据目录。

## 预热扫描顺序测试

`host/crates/daemon/tests/serve_control/` 套件用两种方式驱动守护进程的预热扫描。周期式夹具启动定时器，让它自己走；步进式夹具（`serve_control_warming_steps_with`，由 `common::SweepSteps` 包装）不启动定时器：只有测试提交一步，才扫一次，所以读、调用、扫描的顺序由夹具决定，不由墙上时钟决定。标称间隔仍然决定冷请求等包填充要等多久，按请求触发的预热照常开启。

一步只有在自己那次扫描尝试返回之后才应答：枚举、可能的包填充、预热决策。它不为那次扫描只是排进队列的板卡工作应答，所以要断言排队后果的测试，会在之后再发一个正常请求，在那一轮完成之后读取结果。因此，被门控的填充会卡住应答，被门控的下发不会。枚举失败和周期循环里一样直接结束并应答，不做预热。提交和应答共用一个有限期限；源关闭、驱动停止或期限过期都会让这一步按名字失败，守护进程停掉的那次扫描永远不会应答。

转换后的顺序用例是 `a_sweep_follows_the_board_and_the_digest`（读、第一次调用、两次已应答的扫描、第二次调用），步进契约本身由 `requested_steps_acknowledge_the_scan` 和 `unfinished_steps_and_the_step_driver` 覆盖。第一个合并测试还保留了一个没请求任何步的步进模式用例：`device.status` 仍然预热，对未填充的板卡做冷 `device.run` 仍然被请求自身的规则拒绝（板卡上没有包）。这个拒绝在步进模式下是走配置好的填充预算到达的，但错误种类和消息与关掉预热时一样，所以那条预算路径只是代码审查过，没有被用例证明。调度器回归用例给步进夹具设了 20 ms 的标称间隔，这样一个错误地同时跑周期循环的驱动，会在它们 80 ms 的安静窗口里扫一次；转换后的用例保持 200 ms 间隔。单项检查：

```text
TMPDIR=/tmp cargo test -p hand-daemon --test serve_control a_sweep_follows_the_board_and_the_digest
TMPDIR=/tmp cargo test -p hand-daemon --test serve_control -- requested_steps_acknowledge_the_scan unfinished_steps_and_the_step_driver
```

## 烧录工具解析套件

`cargo test -p hand --test download_tools` 在每个烧录保证宿主（Windows、Linux、macOS）上跑同一批原生端到端用例，没有整文件的平台门控；某个宿主上没跑过就是未验证，不能从另一个宿主推断。每个用例把编译好的 `hand` CLI 拷进一个沙箱安装目录，再把刚编译出来的纯 std 进程夹具拷进配套的 `tools/<package>/` 或显式配置的 PATH 目录。它通过现有的、带所有权感知的 `common::Command`，用绝对路径运行拷出来的 CLI，对着沙箱里的控制替身，每个子进程有独立的配置、PATH 和工作目录。观测结果证明的是哪个二进制被跑起来、它继承了什么 argv、PATH 和当前目录。夹具有一种模式 `download-resource <path>`，读取它收到的原生路径并把那个文件拷到 stdout，通过 `args_os` 进入，在任何 Unicode 参数收集之前，所以资源成功的那一行证明被选中的候选目录确实被渲染并使用了；它不增加 argv 格式、标记、记录文件或控制通道，读失败就是普通的子进程失败。校验器、渲染器和目录推导旁边的单元表覆盖占位符位置、字面替换、原生路径单元和合成的父路径，包括 Windows 的盘符、verbatim 和混合分隔符写法。沙箱关闭时会检查子进程和监听器的清理。

这个套件只在自己的临时根目录里写。它不改构建输出里的 `tools` 目录、真实的 `~/.hand`、父进程环境或用户的安装。PATH 未设置只作用于子命令，被拷贝的 CLI 用的是绝对路径。夹具只在开发时用，不是安装目标，也不是烧录器的依赖；没有用任何生产覆盖环境变量。这些模拟进程和守护进程应答证明的是编排，不是硬件烧录或发布。

## 烧录命令套件

`cargo test -p hand --test download` 在每个烧录保证宿主（Windows、Linux、macOS）上跑同一套，没有整文件的平台门控。烧录器是 `hand-test-support` 里编译出来的纯 std 假烧录器（见上文），所以替身端口是各平台合适的（Windows 上 `COM19`，Unix 上 `/dev/ttyUSB9`），渲染出来的 argv 通过夹具的报告行和无损 argv 记录来证明，不靠 shell 展开。这次改动之前的 46 个用例里有 45 个是共用的；保留的例外 `an_unreadable_image_is_refused` 只在 Unix 上跑，因为它的镜像权限位设置需要 Unix 权限（并且和以前一样，测试进程是 root 时会说明跳过了这个拒绝）。`swd:0` 的 DUT 端口用例（`a_target_on_the_dut_serial_port_lends_it`）跑在同一套共用夹具上。Unix 的 `std::process::abort` 信号用例和这次新增的原生 Windows 状态用例各自单独门控；它们不缩小共用覆盖。

### 烧录需求到测试的对应表

产品插件的烧录需求对应到具名用例如下。共用用例在每个烧录保证宿主上跑；单独门控的例外已标出。由加载器或工作台侧借出决定的场景，在 daemon crate 自己的单元测试里证明；工具解析场景在烧录工具解析套件里证明；那些套件有自己的宿主。

| 需求 | 场景 | 具名用例和宿主 |
| --- | --- | --- |
| `hand download` 渲染文档的 download 块 | 带 download 块的产品被烧录；失败时沿用已有的错误种类 | `the_whole_sequence_runs_in_order`；`a_failing_child_skips_the_post_hook_and_releases`（共用） |
| 读取任何东西之前先筛查烧录参数 | 空参数以退出码 2 退出 | `parser_rejects_an_empty_or_blank_image`；`parser_rejects_an_empty_device`；`parser_rejects_an_empty_target`（共用） |
| 烧录按别名或硬件 ID 选择已配置的 DUT | 选择器匹配不上；别名优先于硬件 ID；板卡上没有发布过任何东西 | `an_unmatched_selector_is_refused`；`selection_prefers_a_configured_alias_over_another_duts_hw_id`；`a_configuration_directory_without_a_dut_is_refused`（共用） |
| 不带选择器的烧录需要恰好一个在线的已配置 DUT | 一个 DUT；多个里只有一个在线；没有唯一的板卡 | `a_single_configured_dut_is_selected_without_a_device_list`；`several_configured_duts_select_the_one_online`；`no_online_configured_dut_is_refused`；`two_online_configured_duts_are_ambiguous`（共用） |
| 烧录要求文档里有 download 块 | 没有块；板卡上没有可用的发布内容；块里没声明 targets | `a_document_without_a_download_block_is_refused`；`a_download_block_without_targets_is_refused`（共用）；包里没有内容或包损坏时的借出归 daemon 的 `lend_refuses_what_it_cannot_serve` 一族（daemon 单元测试）；`a_download_without_any_image_is_refused` 覆盖只能靠板卡解析的拒绝（共用） |
| 烧录镜像来自命令行或文档 | 命令行优先；板卡上的文档解析不出来；镜像不可用 | `a_command_line_image_wins_and_resolves_against_the_working_directory`；`a_download_without_any_image_is_refused`；`an_absent_image_is_refused`；`a_directory_image_is_refused`；`an_unreadable_image_is_refused`（仅 Unix） |
| 烧录通道和波特率由工作台决定 | 别名解析成规范通道名；本地文档的波特率优先；工作台上没有这个通道；SWD 不用 UART；DUT 自己的 `swd:0` 端口借给它的目标 | `a_named_target_keeps_an_alias_the_dut_renames`；`a_channel_list_without_the_documents_channel_is_refused`；`a_no_uart_target_runs_power_hooks_and_reports_nulls`；`a_target_on_the_dut_serial_port_lends_it`（共用）；规范通道的默认波特率见 `a_canonical_target_channel_without_an_entry_downloads_at_the_default_rate`（工具解析套件） |
| 离线的通道在借出之前就被拒绝 | 离线；已借出 | `an_offline_channel_is_refused_before_the_lease`；`a_lent_channel_is_left_to_the_lend`（共用） |
| 烧录在钩子和烧录器之间持有同一个租借 | 顺序；pre 钩子失败会停掉子进程；子进程失败会跳过 post 钩子；租借内的工具解析失败；SWD 电源钩子 | `the_whole_sequence_runs_in_order`；`a_failing_pre_hook_stops_the_child_and_releases`；`a_failing_child_skips_the_post_hook_and_releases`；`a_no_uart_target_runs_power_hooks_and_reports_nulls`（共用）；租借内的工具场景在工具解析套件里 |
| 每条路径上都会归还租借 | 子进程失败；成功后归还失败；第一个失败说了算；恰好一次 | `a_failing_child_skips_the_post_hook_and_releases`；`a_release_failure_after_success_is_reported`；`a_failing_child_outranks_a_failing_release`；各处的 `release_once()` 断言（共用） |
| 声明了的钩子一定运行，不管脚本里有没有定义 | 声明了就一定运行；约定函数名不会启用钩子；按 target 选择；共享钩子；单个省略的钩子 | `a_declared_hook_is_called_although_the_script_lacks_it`；`omitted_hooks_are_skipped_even_when_the_script_defines_them`；`different_targets_run_only_their_own_declared_hooks`；`shared_hook_name_runs_for_both_targets`；`a_post_hook_that_fails_after_the_child_reports_its_own_kind`（共用） |
| 烧录器运行时没有自己的终端 | 文本模式流式输出进度；JSON 模式静默捕获 | `text_mode_streams_progress_and_prints_the_summary`；`json_mode_captures_silently_and_reports_eleven_members`；`programmer_streams_text_mode_routes_progress_to_stderr`；`programmer_streams_json_mode_is_silent_until_completion`（共用） |
| 烧录器失败时连同它的状态一起报告 | 烧录器失败；起不来；在 Windows 上被平台结束；随包工具失败后不替换也不重试 | `a_failing_child_skips_the_post_hook_and_releases`；`a_failing_child_outranks_a_failing_release`；`a_programmer_that_cannot_start_is_a_local_fault`；`programmer_failures_native_status_is_reported_without_a_signal`（仅 Windows）；`programmer_failures_self_signal_reports_the_signal_death`（仅 Unix）；随包工具的失败在工具解析套件里 |
| 烧录报告十一个字段 | 两种模式事实相同；跳过的钩子不出现；具名 target；失败时不打印半个对象；无 UART 时的形状 | `both_modes_report_the_same_facts`；`an_explicit_target_runs_its_own_settings`；`a_no_uart_target_runs_power_hooks_and_reports_nulls`；各处的 `failed()` 断言（共用） |
| 烧录选择声明的 target | 显式指定；只有一个时不需要标志；有多个时必须选；未知；精确匹配；先选 target 再看镜像 | `an_explicit_target_runs_its_own_settings`；`one_declared_target_needs_no_flag`；`several_declared_targets_need_a_choice`；`an_unknown_target_is_refused`；`target_names_match_exactly`；`an_unknown_target_is_reported_before_a_missing_image`（共用） |
| 本地文档故障 | 文档格式错误；model 对不上；借出没有借到端口 | `a_local_document_without_a_plugin_member_is_refused`；`a_missing_product_document_is_refused`；`a_lend_without_the_requested_port_still_releases`；`a_lend_without_the_requested_port_outranks_a_failed_release`（共用） |
| argv 保真（新增） | 空元素；空格/中文；字面引号；结尾反斜杠；shell 元字符；替换进去的花括号不会被二次扫描；带空格/中文的镜像路径；显式/默认 target | `programmer_argv_elements_reach_the_child_losslessly`；`programmer_argv_substituted_braces_are_not_rescanned`；`programmer_argv_image_paths_with_spaces_and_chinese_stay_one_value`；`programmer_argv_explicit_target_selects_its_own_command`；`programmer_argv_default_target_runs_the_only_declared_command`（共用） |
| 流契约（新增） | CLI 的 stdin 还活着时子进程读到 stdin EOF；同时超过 1 MiB 的捕获；恰好 2000 字节的尾部；用闩保证 JSON 静默 | `programmer_streams_child_reads_eof_on_a_closed_stdin`；`programmer_streams_captures_the_last_mib_of_simultaneous_streams`；`programmer_streams_failure_quotes_the_last_2000_bytes_of_each_stream`；`programmer_streams_text_mode_routes_progress_to_stderr`；`programmer_streams_json_mode_is_silent_until_completion`（共用） |
| 工具解析 | 可执行路径跳过查找；配套安装；原生文件名；随包工具重名；PATH 兜底；恢复诊断；环境/报告不变；工具目录；只渲染一次；原生路径编码；资源 | 烧录工具解析套件的具名用例（所有烧录保证宿主）；`programmer_argv_substituted_braces_are_not_rescanned`（共用） |
| 加载器校验 | targets 字段格式错误；target 名的身份规则；块/target 的形状 | daemon crate 的加载器单元测试（`host/crates/daemon/src/plugin/tests.rs`），不在本套件 |
| 工作台侧的借出决策 | 别名/规范名和波特率的解析；只借板卡、不借 UART 的租借 | daemon crate 的 manager 单元测试（`host/crates/daemon/src/channel/manager.rs`）和工具解析套件 |
| 假烧录器契约 | 版本 1 的控制项；argv 记录往返；stdin EOF 时的 null/一个字节；报告和退出码；刷出后中止 | `hand-test-support` 库测试：`argv_record_round_trips_boundary_arguments`；`argv_record_rejects_truncation_trailing_bytes_and_foreign_tags`；`fixture_eof_accepts_null_and_refuses_input_byte`；`fixture_reports_records_and_exits_with_the_configured_code`；`fixture_self_signal_aborts_after_flushing_non_newline_tails`（仅 Unix） |

这里明确不覆盖的：Windows 上 device setup 的"板卡成功、本地写入失败"是范围外的覆盖跟进项；硬件烧录、驱动和串口的正确性从来不由替身证明。只在 Unix 上跑的 `an_unreadable_image_is_refused` 和 `programmer_failures_self_signal_reports_the_signal_death` 在 Windows 上不跑，只在 Windows 上跑的状态用例在 Unix 上不跑；命令套件里其他具名用例都是共用的。

## 支撑进程夹具和产品排除

`hand-test-support` 是只在开发时用的 workspace 包（`publish = false`、`autobins = false`），通过 `hand` 的 dev-dependencies 使用，从不出现在它的正常依赖图里。它不声明可安装的夹具二进制目标。构建脚本直接调用 Cargo 的 `RUSTC`，把一个很薄的纯 std 入口和当前的库夹具逻辑编译成新的 `OUT_DIR` 输出。源路径是受跟踪的重跑输入；原生编译失败会让构建停下，而不是选一个过期的可执行文件。`HOST != TARGET` 时，夹具明确不可执行。

原生单元测试会拉起这个夹具并检查它源码是否新鲜。挂起、在有限定时器上自行释放的继承输出写入器、stdin EOF 和一字节输入闩、stdout/stderr 同时大量输出、持锁者、无人应答的停止请求、身份观测、烧录工具 argv 记录和单次 download-resource 读取，都是内部测试模式，不是对外发布的命令或外部证据格式。普通库模块让夹具逻辑继续被 Rust 测试和 clippy 覆盖；测试从不递归调用 Cargo。

## 烧录假烧录器

烧录套件的烧录器替身是第二个纯 std 可执行文件，由同一个 `hand-test-support` 构建脚本在进程夹具旁边编译出来：一个薄入口加上共享的 `download_fake_programmer` 模块，用 Cargo 的 `RUSTC` 编成新的 `OUT_DIR` 输出，按源路径跟踪，每次构建都覆盖，只支持原生（`HOST == TARGET`；交叉编译只是编译证据，不能执行）。测试通过 `hand-test-support::fixtures::download_fake_programmer()` 拿到它，不走签入的二进制、`target/debug/examples`、测试进程的环境或嵌套的 Cargo 调用。和所有只在开发时用的夹具一样，它不是安装目标：`cargo install --path host/crates/hand` 不构建 dev-dependency，只安装 `hand`/`hand.exe`。

它的行为只通过设在被拉起的 `hand` CLI 上的、限定作用域的环境变量来配置，生产环境的烧录会把它继承给烧录器；被测的 argv 只带文档里的值。每个变量都是可选的；空值或非法值会让夹具失败，而不是选一个默认值。版本 1 的控制项：

| 变量 | 含义 / 默认 |
| --- | --- |
| `HAND_FAKE_ARGV_RECORD` | 写入无损 argv 记录的路径：`HAND_FAKE_ARGV_V1\n`、一个宿主标记字节、一个小端参数个数，然后每个参数是一个小端单元数和它的原始 Unix 字节或 UTF-16LE 单元。测试通过 `hand-test-support::fixtures::read_argv_record` 读回来。 |
| `HAND_FAKE_RUN_MARKER` | 烧录器一启动就写入 `ran\n` 的路径。 |
| `HAND_FAKE_REPORT` | `none`（默认）、`port-baud-image` 或 `target-port-image`；每种都恰好消耗三个被测参数并输出自己的标签，所以 boot/app 名保持为字面 argv 值。 |
| `HAND_FAKE_EXIT_CODE` | 十进制 0–255，默认 0。可移植的数字退出码绝不会被当成 Unix 信号上报。 |
| `HAND_FAKE_STDOUT_FILE` / `HAND_FAKE_STDERR_FILE` | 两个文件的内容由各自流的并发写入器原样写到 stdout/stderr；两个写入器都会被 join 并检查，两个流都在终止前刷出，所以信号死亡不会留下缓冲的尾巴。 |
| `HAND_FAKE_REQUIRE_STDIN_EOF` | 设为 `1` 时，要求一次非空缓冲区的 stdin 读在成功之前返回 EOF；任何输入字节或读错误都让夹具失败，所以被忽略的控制或零长度缓冲区读无法伪造 EOF。被阻塞的读由测试框架设上限，夹具自己不设时限。 |
| `HAND_FAKE_READY_MARKER` / `HAND_FAKE_RELEASE_MARKER` | 一对闩路径，要么都给要么都不给：流刷出之后夹具写入 `ready\n` 并等待 release 文件；这个等待由测试框架设上限。 |
| `HAND_FAKE_SELF_SIGNAL` | 仅 Unix 的 `abort`，调用 `std::process::abort()` 并以 SIGABRT 终止；没有外部信号工具、额外的 unsafe 豁免或 Windows 上的数字替代。 |

这个替身的实现边界正好是六个路径：`host/crates/test-support/build.rs`、`host/crates/test-support/fixtures/download_fake_programmer.rs`、`host/crates/test-support/src/fixtures/download_fake_programmer.rs`、`host/crates/test-support/src/fixtures/mod.rs`、`host/crates/hand/tests/download.rs` 和本文档。具名的夹具自测会自己拉起这个可执行文件，包括 null stdin 下的 stdin-EOF 接受、把一个管道输入字节当作普通夹具失败拒绝，以及 SIGABRT 之前 Unix 上非换行结尾的已刷出尾部。

用 Cargo 检查正常依赖图和产品构建/安装：

```text
cargo tree -p hand --locked --edges normal
cargo build -p hand --release --locked
cargo install --path host/crates/hand --locked --root target/lifecycle-install
```

正常依赖图里不能有 `hand-test-support`，安装根目录里只能有 `hand`/`hand.exe` 这一个可执行文件。如果示例里的安装根目录已经存在，就另选一个没用过的；不要擦掉用户的构建或安装数据。可以用一个单独的没用过的 `--target-dir` 检查冷启动的单项测试构建，不需要脚本，也不做破坏性清理。

## 守护进程槽位

占端点的 `hand` 套件共用一个槽位：这个用户真实的守护进程槽位，它的锁、日志以及 Unix 上的 socket 都在真实状态目录里。一个进程级互斥锁把槽位一次交给一个测试；先拿到锁的会停掉正在应答的守护进程（用产品自己的 stop，并忽略它"没有守护进程"的拒绝），测试一直持有槽位，直到它检查过的清理完成。所以拿槽位会停掉开发者自己的守护进程，套件会把它们守护进程的输出追加到真实的 `daemon.log`。在同一个沙箱里，槽位从一个夹具传给下一个夹具，不再停一次；一个生命周期把槽位交给两个活着的端点使用者时会 panic，而不是死锁。沙箱的临时根目录只放工作目录、配置和诊断信息；只有当产品自己的 status 报告未运行、真实的锁已释放时，清理才算成功。

## 自有进程的清理

测试框架对它启动的一切都保留直接的进程能力：它创建的子进程句柄，加上那个命令自有的捕获、stdin 和 worker 状态。强制结束只限于这些能力——`kill`、`try_wait` 和有限次数的回收。名字、日志、报告的 PID、持锁者和父子关系从来不用来选终止目标，所以过期或被复用的 PID 不可能变成所有权，也没有测试靠查进程表来决定清理。

有两条清理路径，都不列进程。直接拥有的前台守护进程，会被要求在两秒内停止；如果还在跑，就通过保留的子进程句柄强制结束并回收。分离的守护进程只通过产品自己的 `daemon stop` 停止，它必须成功退出并回答一个已停止的状态。无论哪条路，清理只有在产品自己的 `daemon status` 报告未运行、真实状态目录的锁已释放、每个直接拥有的命令、捕获和 worker 都已释放之后才算成功，并且都在同一个十秒清理期限内。对沙箱里的分离守护进程，停止超时、失败或回答了格式不对的内容，都是一次被检查的失败，即使之后观察到守护进程已停或锁后来释放了也一样。直接拥有的前台守护进程是例外：这种回答之后，它保留的子进程能力仍然可以强制结束并回收那个实例。已经确认停掉的守护进程不需要再发停止请求；刚结束停止后锁才释放的，给它有限的时间稳定下来，而不是再触发一次停止。锁空闲、端点无响应或 status 读不出来，单独都不算清理完成。

普通后代进程和比启动者活得更久的分离守护进程，不会被收养、枚举或认领为已终止。这是每个宿主上都有文档记载的限制：一次失败的测试可能在开发者机器或 CI 上留下一个无人拥有的后代进程或一个不响应的分离守护进程，这个测试框架不会自动回收它，也不承诺 CI 会回收。清理失败会保留它的产物根目录和名字，并在返回的失败和保留的产物里都写明诊断位置以及那个可能残留的进程；其余记录只是诊断信息：命令参数、超时/退出的区别、部分输出和最后一次有效状态。

## 命令和清理的时限

被守护的命令有 30 秒的正常执行时限，包括启动、等待进程和捕获流 EOF。直接退出之后，捕获在原期限内最多还有两秒。超时是错误，绝不是被强制结束的子进程的普通输出或退出状态。部分输出留作诊断。非阻塞捕获和有限时间的 worker 完成避免了无条件的 reader join；增量输出和保留的 stdin 写入器支持交互式调用方。

清理总共最多十秒，其中优雅停止、状态观测和锁稳定各最多两秒。轮询尝试带着外层的绝对期限，并预留 `min(10 秒, 尝试时限 / 4)` 给清理。捕获和清理都不会重置循环的时钟。尝试的清理没做完就返回失败并保留所有权，允许之后显式地再做一次被检查的关闭。更长的命令选一个显式的有限时限；没有开关能去掉这些上限。

## 显式关闭和普通测试失败

每条成功的、拥有子进程或守护进程的路径，在业务断言之后都会检查 `shutdown()` 或一个检查结果的作用域辅助函数，包括每一轮拥有。显式的清理错误会让 Rust 测试失败。只用替身的用例也会检查有限的子进程、捕获和监听器 worker 清理，但不会凭空造出守护进程所有权。保留所有原有的业务断言。

关闭只有在直接拥有的强制结束和回收、捕获和 worker 释放、需要时的已校验分离停止应答、有效的未运行 `daemon status` 观测和真实锁空闲之后才算成功。成功后它是幂等的，不会再停第二次；清理失败会先释放直接拥有的 stop/status 命令和捕获，然后保留未了结的所有者和诊断信息，供显式的被检查重试。临时数据只在确认释放之后才删除。ConPTY 渲染、输入和原生关闭 worker 仍然在保留的绝对期限内。

紧急 Drop 是有界的、不 panic、尽力而为，失败时保留诊断信息。它平时的 stderr 消息不会自动让一个通过的 libtest 用例失败，也不能替代显式的被检查清理。没有全局失败登记表或日志扫描器；漏掉的清理检查是调用方的缺陷，在普通审查中发现。

有意的失败和展开回归可以用从属进程。它们的父进程断言预期的失败、保留的所有权和之后被检查的释放，并清理保留的夹具。测试内部的记录和闩仍然是有用的断言；不存在对外解析的清理标记契约。

## Windows 控制台行为

ConPTY 套件针对一个命名管道替身启动真正的 `hand channel attach` 二进制。它检查：

- 键入的字节不需要回车就立即送达，说明是 raw 输入而不是行缓冲输入。
- 转义前缀和 Ctrl-C 按字面处理，`Ctrl-A Ctrl-C` 干净地结束挂载，不会作为输入到达通道。
- 在转义退出之前已经发出的一次下发会到达客户端的输出。

一个独立的小 `cmd.exe` 启动/输出测试和挂载用例分开跑。它的 Cargo 结果有助于区分同一次运行里是控制台创建或设置失败，还是应用失败；它不是每个用例的前置条件。创建失败、缺少预期输出、意外状态、应用崩溃和超时都会让普通 Rust 测试失败。没有限制白名单、非必需模式、成功提前返回跳过或控制台事件记账协议。

这些测试不直接检查之前控制台模式的恢复，不得被描述成证明了这一点。Unix 终端测试仍然是原生对应物；在别处跑一个被 cfg 排除的 Windows 目标，不能证明控制台执行。

## 审查和限制

普通审查检查规范、保留的业务断言、完整的拥有调用清理、安全的进程身份、只在开发时用的依赖和已批准的生产源码边界。不要求一对强制审查报告、逐行引用的证明档案或自动范围检查器。历史归档的工作流文档不是当前指令。

本地 Cargo 结果不能确立 CI 服务的必需检查保护。实际的服务端保护与本地生命周期验收是两回事。替身不验证实体硬件、烧录或驱动正确性。故意逃逸的后代进程和外部测试进程中止后的清理，仍然在生命周期保证之外。不承诺对过期或被篡改的日志、被省略的断言有自动保护。

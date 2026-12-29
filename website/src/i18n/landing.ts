export type Locale = 'en' | 'zh-cn';
export type IconName = 'multiplex' | 'lease' | 'package' | 'program' | 'agent' | 'identity';

const en = {
	meta: {
		title: 'HANDPoly — Hardware Automation aNd Debugger',
		description: 'With HANDPoly, AI coding agents and CI jobs can flash firmware and read serial logs using a HANDPoly board or Raspberry Pi Pico 2.',
	},
	nav: {
		skip: 'Skip to content', menu: 'Navigation', why: 'Why HAND', features: 'Features',
		hardware: 'Hardware', quickstart: 'Quick start', docs: 'Docs', github: 'GitHub',
	},
	hero: {
		eyebrow: 'Hardware Automation aNd Debugger',
		title: 'Give AI agents',
		emphasis: 'hands on hardware.',
		subtitle: 'One board, one USB cable. Give your coding agent or CI pipeline the power to flash firmware, control devices, and read serial logs from the command line.',
		primary: 'Get started',
		secondary: 'View on GitHub',
		points: [
			'The RP2354B runs MicroPython scripts and provides SWD debugging.',
			'The USB-C port marked PC connects the host to the onboard USB 2.0 hub.',
			'ADC0–ADC7 can sample analog signals or serve as digital IO.',
		],
		flow: ['AI agent', 'HAND daemon', 'HANDPoly Board', 'Target device'],
		figureAlt: 'An agent talks to the HAND daemon. The daemon connects to the HANDPoly board over USB-C. The board exposes UART, SWD and USB to the target.',
	},
	why: {
		title: 'Why HAND?',
		lead: 'An agent can write and build firmware on its own. What happens when it needs to test that code on a real board?',
		items: [
			{
				title: 'A replug renames every port',
				body: 'Move a USB hub and COM5 becomes COM12. HAND identifies each board by a permanent hardware ID, so the same command still works.',
			},
			{
				title: 'The flasher needs your serial port',
				body: 'Close the terminal and you can miss the first 200 ms of boot logs. HAND pauses your session during flashing and resumes it automatically.',
			},
			{
				title: 'Settings stay on one laptop',
				body: 'Move the board to a colleague’s desk or a CI runner. The board carries its channel names, baud rates and reset scripts with it.',
			},
			{
				title: 'A reset still needs a human',
				body: 'When a target freezes overnight, an agent can call a MicroPython function on HANDPoly to cycle power or switch a USB or UART path.',
			},
		],
	},
	features: {
		title: 'Control hardware from code',
		items: [
			{ icon: 'multiplex', title: 'Share one serial port', body: 'Stay in a live terminal while an agent reads history or sends commands. The daemon buffers each channel even when no terminal is open.' },
			{ icon: 'lease', title: 'Lend ports to flashers', body: 'hand download gives esptool, stm32flash or probe-rs temporary access, runs the power hooks, and returns the port even on failure.' },
			{ icon: 'package', title: 'Carry settings on the board', body: 'Publish plugin.json and a MicroPython script to flash once. The same configuration works on Linux, Windows and macOS.' },
			{ icon: 'program', title: 'Script board actions', body: 'Use hand.debug to select a debug mode. On HANDPoly, scripts can also control power rails with hand.power and switch USB paths with hand.mux("usb").' },
			{ icon: 'agent', title: 'Get structured results', body: 'Use --json to read one object. The CLI reserves stdout for the result and reports failures as structured errors on stderr.' },
			{ icon: 'identity', title: 'Keep a stable identity', body: 'Address each board by its 16-digit hexadecimal hw_id. Channel names such as serial:0 and swd:0 stay the same when you reconnect.' },
		] as { icon: IconName; title: string; body: string }[],
	},
	hardware: {
		title: 'Hardware at a glance',
		lead: 'Both boards support serial logging, SWD and MicroPython via the HAND CLI.',
		link: 'Hardware reference',
		close: 'Close the board preview',
		zoom: 'Zoom in on board details',
		handpoly: {
			name: 'HANDPoly Board',
			alt: 'HANDPoly board with the host USB-C port on the far edge, the RP2354B near the center and the ADC header above it.',
			enlarge: 'Enlarge HANDPoly board',
			badge: 'Official hardware board open-sourcing soon',
			description: 'Monitor four UARTs, switch USB paths and control seven power outputs. Use eight ADC pins to sample analog signals.',
		},
		pico2: {
			alt: 'Raspberry Pi Pico 2 with an RP2350, Micro USB port, BOOTSEL button and two rows of gold contacts.',
			enlarge: 'Enlarge Raspberry Pi Pico 2',
			description: 'Flash the HAND firmware to use Pico 2 as a serial bridge and SWD probe. Read logs while you debug an independently powered target.',
		},
	},
	quickstart: {
		title: 'From source to first flash',
		lead: 'Start in a checkout of the HAND repository with Rust installed. The daemon starts on demand.',
		steps: [
			['Install the CLI', 'Build and install hand from the repository root.'],
			['Connect the board', 'Use USB-C for HANDPoly or Micro USB for Pico 2. Find the hardware ID in the device list.'],
			['Publish a plugin', 'Check .hand/plugin.json first. Stop the running product and replace the example ID with yours before publishing.'],
			['Flash and read logs', 'This HANDPoly example needs a power_on function, a declared swd target and a firmware ELF file.'],
		],
		link: 'Read the quick start guide',
	},
	agent: {
		title: 'A manual your agent can read',
		body: 'Run one command to print the complete CLI manual offline, even without a daemon or a board. Web tools can read llms.txt directly.',
		link: 'CLI reference',
	},
	copy: { idle: 'Copy', done: 'Copied', error: 'Select and copy the text' },
	footer: {
		top: 'Back to top', tagline: 'Hardware Automation aNd Debugger',
		license: 'Apache License 2.0', copyright: '© 2026 Xiaomi Corporation.',
		links: [
			{ label: 'Docs', href: 'docs' }, { label: 'GitHub', href: 'repo' },
			{ label: 'Hardware spec', href: 'repo-doc-hardware' },
			{ label: 'License', href: 'repo-license' }, { label: 'Notice', href: 'repo-notice' },
		],
	},
};

const zh: typeof en = {
	meta: {
		title: 'HANDPoly — 硬件自动化与调试工具',
		description: '使用 HANDPoly，AI 编程智能体和 CI 任务可以通过 HANDPoly 板卡或 Raspberry Pi Pico 2 烧录固件、读取串口日志。',
	},
	nav: {
		skip: '跳到正文', menu: '导航', why: '为什么用 HAND', features: '核心特性',
		hardware: '硬件', quickstart: '快速开始', docs: '文档', github: 'GitHub',
	},
	hero: {
		eyebrow: 'Hardware Automation aNd Debugger',
		title: '让 AI 智能体',
		emphasis: '动手调试硬件。',
		subtitle: '一块控制板，一根 USB 线。AI 编程智能体和 CI 任务都能通过命令行烧录固件、控制设备、读取串口日志。',
		primary: '快速开始', secondary: '在 GitHub 上查看',
		points: [
			'RP2354B 运行 MicroPython 脚本，并提供 SWD 调试功能。',
			'标有 PC 的 USB-C 接口用于连接主机和板载 USB 2.0 集线器。',
			'ADC0 至 ADC7 可采集模拟信号，也可用作数字 IO。',
		],
		flow: ['AI 智能体', 'HAND 守护进程', 'HANDPoly 板卡', '目标设备'],
		figureAlt: '智能体通过 HAND 守护进程，经 USB-C 连接 HANDPoly 板卡。板卡通过 UART、SWD 和 USB 与目标设备通信。',
	},
	why: {
		title: '为什么用 HAND？',
		lead: '智能体已经能独立编写和编译固件。到了真机验证这一步，还有哪些操作需要人来完成？',
		items: [
			{ title: '插拔一次，串口名就变了', body: '换个 USB 集线器，COM5 就可能变成 COM12。HAND 用固定的硬件 ID 识别板卡，原来的命令照样能用。' },
			{ title: '烧录工具和终端争用串口', body: '关掉终端再烧录，容易错过启动后前 200 毫秒的日志。HAND 在烧录时暂停终端会话，结束后自动恢复。' },
			{ title: '换台电脑就得重新配置', body: '通道别名、波特率和复位脚本都保存在板卡上。把板子接到同事的电脑或 CI 节点，原有配置跟着走。' },
			{ title: '每次重启都要人动手', body: '即使目标板在深夜死机，智能体也能调用 HANDPoly 上的 MicroPython 函数，重新上电或切换 USB、UART 通路。' },
		],
	},
	features: {
		title: '用代码控制硬件',
		items: [
			{ icon: 'multiplex', title: '多人共用一个串口', body: '你可以在终端实时看日志，智能体同时读取历史记录或发送命令。即使关闭所有终端，守护进程也会持续缓存每个通道的数据。' },
			{ icon: 'lease', title: '烧录时自动租借端口', body: 'hand download 把端口临时交给 esptool、stm32flash 或 probe-rs，执行烧录前后的上下电钩子，即使失败也会归还端口。' },
			{ icon: 'package', title: '配置跟着板卡走', body: '将 plugin.json 和 MicroPython 脚本发布到板载 Flash，同一套配置就能在 Linux、Windows 和 macOS 上使用。' },
			{ icon: 'program', title: '用脚本控制板卡', body: '用 hand.debug 选择调试模式。在 HANDPoly 上，还能通过 hand.power 控制电源轨，用 hand.mux("usb") 切换 USB 通路。' },
			{ icon: 'agent', title: '让智能体直接读取结果', body: '使用 --json 获取单个对象。CLI 只将有效载荷写入 stdout，失败时向 stderr 写入结构化错误。' },
			{ icon: 'identity', title: '固定板卡与通道标识', body: '每块板卡都有固定的 16 位十六进制 hw_id。重新插拔后，serial:0、swd:0 等通道名保持不变。' },
		],
	},
	hardware: {
		title: '硬件速览',
		lead: '两款板卡共用 HAND CLI，都支持串口日志、SWD 调试和 MicroPython 脚本。',
		link: '查看硬件参考',
		close: '关闭板卡大图',
		zoom: '放大板卡细节',
		handpoly: {
			name: 'HANDPoly 板卡',
			alt: 'HANDPoly 板卡，上沿是连接主机的 USB-C 接口，中部是 RP2354B 主控，主控上方为 ADC 排针。',
			enlarge: '放大查看 HANDPoly 板卡',
			badge: '官方硬件板即将开源',
			description: '同时监听 4 路 UART，切换 USB 通路，控制 7 路电源输出，还能通过 8 路 ADC 采集模拟信号。',
		},
		pico2: {
			alt: 'Raspberry Pi Pico 2 板卡，带有 RP2350 主控、Micro USB 接口、BOOTSEL 按键和两排金色焊盘。',
			enlarge: '放大查看 Raspberry Pi Pico 2',
			description: '刷入 HAND 固件后，Pico 2 可同时用作串口桥和 SWD 调试器。给目标板单独供电，即可边调试边读日志。',
		},
	},
	quickstart: {
		title: '从源码到第一次烧录',
		lead: '先安装 Rust 工具链，进入 HAND 仓库根目录。守护进程会按需自动启动。',
		steps: [
			['安装命令行工具', '在仓库根目录从源码构建并安装 hand。'],
			['连接板卡', '用 USB-C 数据线连接 HANDPoly，或用 Micro USB 数据线连接 Pico 2。在设备列表中找到硬件 ID。'],
			['发布产品插件', '先校验 .hand/plugin.json。发布前请停掉正在运行的产品，并把示例 ID 换成你的板卡 ID。'],
			['烧录并读取日志', 'HANDPoly 示例需要插件定义 power_on 函数、声明 swd 目标，并准备好 ELF 固件文件。'],
		],
		link: '查看快速开始指南',
	},
	agent: {
		title: '一条命令，给智能体一本手册',
		body: '即使没有守护进程和板卡，也能离线输出完整的 CLI 手册。支持联网的工具可以直接读取 llms.txt。',
		link: 'CLI 参考',
	},
	copy: { idle: '复制', done: '已复制', error: '请手动选择并复制' },
	footer: {
		top: '回到顶部', tagline: '硬件自动化与调试工具',
		license: '采用 Apache 2.0 许可协议', copyright: '© 2026 Xiaomi Corporation.',
		links: [
			{ label: '文档', href: 'docs' }, { label: 'GitHub', href: 'repo' },
			{ label: '硬件规范', href: 'repo-doc-hardware' },
			{ label: '许可协议', href: 'repo-license' }, { label: 'NOTICE', href: 'repo-notice' },
		],
	},
};

export const copy = { en, 'zh-cn': zh };

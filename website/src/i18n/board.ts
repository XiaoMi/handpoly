import type { Locale } from './landing';

type Port = {
	name: string;
	task: string;
	detail: string;
};

interface Board {
	title: string;
	description: string;
	legend: [string, string, string];
	host: string;
	hub: string;
	target: string;
	ports: [Port, Port, Port, Port];
}

export const board: Record<Locale, Board> = {
	en: {
		title: 'HANDPoly board topology',
		description:
			'The host connects to the CUB2041 hub over USB-C. USB1 connects the CH344Q bridge to four UARTs on the target board. USB2 routes USB data through a switch. USB3 connects the RP2354B controller to the SWD debug port on J19. USB4 supplies an always-on USB-A expansion port.',
		legend: ['Host', 'Target', 'Debug'],
		host: 'Host PC',
		hub: 'USB 2.0 HS hub',
		target: 'Target board',
		ports: [
			{ name: 'CH344Q', task: '4-channel UART bridge', detail: 'serial:0 – serial:3' },
			{ name: 'USB 2.0 mux', task: 'USB path selection', detail: 'host / external' },
			{ name: 'RP2354B', task: 'MicroPython · CMSIS-DAP', detail: 'swd:0 · J19' },
			{ name: 'USB-A', task: 'Expansion port', detail: 'Always on' },
		],
	},
	'zh-cn': {
		title: 'HANDPoly 板卡拓扑',
		description:
			'宿主机通过 USB-C 接入 CUB2041 集线器。USB1 经 CH344Q 桥接目标板的四路串口，USB2 通过切换开关选择 USB 通路，USB3 连接 RP2354B 主控，通过 J19 提供 SWD 调试，USB4 提供常开的 USB-A 扩展口。',
		legend: ['主机', '目标板', '调试'],
		host: '宿主机',
		hub: 'USB 2.0 高速集线器',
		target: '目标板',
		ports: [
			{ name: 'CH344Q', task: '四路 UART 串口桥', detail: 'serial:0 – serial:3' },
			{ name: 'USB 2.0 切换开关', task: '选择 USB 数据通路', detail: 'host / external' },
			{ name: 'RP2354B', task: 'MicroPython · CMSIS-DAP', detail: 'swd:0 · J19' },
			{ name: 'USB-A', task: '扩展接口', detail: '常开' },
		],
	},
};

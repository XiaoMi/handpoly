const group = (label, zh, directory) => ({
	label,
	translations: { 'zh-CN': zh },
	items: [{ autogenerate: { directory } }],
});

// One sidebar for every locale: each directory is resolved inside that locale's content root.
export const sidebar = [
	{ slug: 'docs', translations: { 'zh-CN': '文档首页' } },
	group('Getting started', '快速开始', 'docs/getting-started'),
	group('Guides', '指南', 'docs/guides'),
	group('Reference', '参考', 'docs/reference'),
	group('Hardware', '硬件', 'docs/hardware'),
	group('Contributing', '参与开发', 'docs/contributing'),
];

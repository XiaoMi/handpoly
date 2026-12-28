import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import starlightLinksValidator from 'starlight-links-validator';
import starlightLlmsTxt from 'starlight-llms-txt';
import { satteri } from '@astrojs/markdown-satteri';
import { contentLinksPlugin } from './markdown-content-links.mjs';
import { basePath, repoUrl, siteUrl } from './site.config.mjs';
import { sidebar } from './src/sidebar.mjs';

export default defineConfig({
	site: siteUrl,
	base: basePath === '/' ? undefined : basePath,
	markdown: { processor: satteri({ mdastPlugins: [contentLinksPlugin({ base: basePath, repoUrl })] }) },
	integrations: [
		starlight({
			title: 'HANDPoly',
			description: 'Hardware Automation aNd Debugger — give AI coding agents and CI jobs physical hands on real hardware.',
			favicon: '/favicon.svg',
			customCss: ['./src/styles/starlight.css'],
			components: {
				SiteTitle: './src/components/Brand.astro',
				MarkdownContent: './src/components/DocsContent.astro',
			},
			defaultLocale: 'root',
			locales: {
				root: { label: 'English', lang: 'en' },
				'zh-cn': { label: '简体中文', lang: 'zh-CN' },
			},
			social: [{ icon: 'github', label: 'GitHub', href: repoUrl }],
			editLink: { baseUrl: `${repoUrl}/edit/main/website/` },
			lastUpdated: true,
			plugins: [starlightLlmsTxt(), starlightLinksValidator()],
			sidebar,
		}),
	],
});

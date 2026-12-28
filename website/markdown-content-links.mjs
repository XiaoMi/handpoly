// Starlight does not apply the Astro `base` to links and images authored in Markdown, and every
// root-relative URL in this site is internal, so this plugin prefixes the base at build time.
// It also resolves the %REPO% token, so repository links follow site.config.mjs.
export const contentLinksPlugin = ({ base, repoUrl }) => {
	const rewrite = (node, ctx) => {
		const { url } = node;
		if (typeof url !== 'string') return;
		const resolved = url.replaceAll('%REPO%', repoUrl);
		const prefixed = base !== '/' && resolved.startsWith('/') && !resolved.startsWith('//') ? base + resolved : resolved;
		if (prefixed !== url) ctx.replaceNode(node, { ...node, url: prefixed });
	};

	return {
		name: 'content-links',
		link: rewrite,
		image: rewrite,
	};
};

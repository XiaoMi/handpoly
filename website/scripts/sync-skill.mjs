import { readFileSync, mkdirSync, statSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { repoUrl } from '../site.config.mjs';

const website = fileURLToPath(new URL('..', import.meta.url));
const source = 'host/crates/hand/src/skill.md';
const target = join(website, 'src', 'content', 'docs', 'docs', 'reference', 'cli.md');

// The page title comes from the frontmatter, so the manual's own H1 is dropped.
const body = readFileSync(join(website, '..', source), 'utf8')
	.replaceAll('\r\n', '\n')
	.replace(/^<!--[\s\S]*?-->\s*/, '')
	.replace(/^# .*\n+/, '');

function lastUpdated() {
	try {
		const date = execFileSync('git', ['log', '-1', '--format=%cI', '--', source], {
			cwd: join(website, '..'),
			encoding: 'utf8',
			stdio: ['ignore', 'pipe', 'ignore'],
		}).trim();
		if (date) return date;
	} catch {
		// No Git history is available.
	}
	return statSync(join(website, '..', source)).mtime.toISOString();
}

const description =
	'The complete hand manual: command groups, flags, output contracts and exit statuses. Generated from the source hand --skill prints.';

const page = `---
title: CLI reference
description: ${JSON.stringify(description)}
lastUpdated: ${lastUpdated()}
editUrl: ${repoUrl}/edit/main/${source}
---

:::note
This page is generated from \`${source}\`, the manual \`hand --skill\` prints. Edit the source, not this page.
:::

${body}`;

mkdirSync(dirname(target), { recursive: true });
writeFileSync(target, page);
console.log(`sync-skill: wrote ${target}`);

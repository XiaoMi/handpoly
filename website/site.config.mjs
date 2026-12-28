// Deployment identity, in one place. Local builds serve the site at the root; the Pages workflow
// sets BASE_PATH to the project path. Override any of them with SITE_URL, BASE_PATH and REPO_URL.
export const siteUrl = process.env.SITE_URL ?? 'https://xiaomi.github.io';
export const basePath = process.env.BASE_PATH ?? '/';
export const repoUrl = process.env.REPO_URL ?? 'https://github.com/XiaoMi/handpoly';

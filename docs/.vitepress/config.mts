import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { defineConfig, type DefaultTheme, type HeadConfig } from 'vitepress';
import { slug } from 'github-slugger';
import { buildPagefindIndex, collectSearchPages, pagefindDevMiddleware } from './search-index.mts';
import { themeStartup } from './theme-startup.mts';

const domain = readFileSync(new URL('../public/CNAME', import.meta.url), 'utf8').trim();
const origin = `https://${domain}`;
const siteTitle = 'Dotfiles';
const authorName = 'Stuart Neivandt';
const authorUrl = 'https://stuartneivandt.com/';
const authorId = `${authorUrl}#person`;
const repositoryUrl = 'https://github.com/sneivandt/dotfiles';
const heroImage = `${origin}/assets/logo-hero.png`;
const heroImageId = `${origin}/#logo-image`;
const heroImageAlt = 'Dotfiles by Stuart Neivandt logo';
const ogImage = `${origin}/assets/og-image.png`;
const ogImageAlt = 'Dotfiles: Arch Linux and Windows setup managed with a Rust CLI by Stuart Neivandt';
const pageSources = Object.fromEntries(
  ['guides', 'reference', 'development'].flatMap((section) =>
    readdirSync(new URL(`../content/${section}/`, import.meta.url))
      .filter((name) => name.endsWith('.md'))
      .map((name) => [name.slice(0, -3), `${section}/${name}`]),
  ),
);
const page = (name: string): DefaultTheme.SidebarItem => ({
  text: readFileSync(new URL(`../content/${pageSources[name]}`, import.meta.url), 'utf8').match(/^title: (.+)$/m)![1],
  link: name === 'index' ? '/' : `/${name}`,
});
const group = (text: string, pages: string[]): DefaultTheme.SidebarItem => ({
  text,
  collapsed: false,
  items: pages.map(page),
});

const guide = [
  group('Start here', ['quickstart', 'security-and-trust', 'everyday-commands']),
  group('Customize your setup', [
    'profiles-and-categories', 'manage-home-links', 'private-overlays',
  ]),
  group('Platforms and packages', ['arch-desktop', 'windows-and-wsl', 'package-management']),
  group('Developer tools', ['shells', 'vim-and-neovim', 'visual-studio-code', 'ai-agents']),
  group('Troubleshoot and recover', [
    'troubleshooting', 'startup-problems', 'remove-or-move-dotfiles',
  ]),
];
const tasks = [
  page('task-reference'),
  group('Repository, shell, and CLI', [
    'repository', 'launcher', 'path',
    'completions', 'login-shell',
  ]),
  group('Files and Git', [
    'symlinks', 'file-permissions', 'git-config', 'git-hooks',
  ]),
  group('Packages and editors', [
    'packages', 'paru', 'recipe-versions',
    'package-recipes', 'aur-packages', 'vs-code-extensions',
  ]),
  group('System and Windows', [
    'system-files', 'systemd-units',
    'registry', 'developer-mode',
  ]),
  group('Agents and overlays', [
    'agent-settings', 'apm-packages', 'overlay-scripts',
  ]),
  group('Validation', [
    'config-files', 'config-diagnostics',
    'symlink-sources', 'apm-plugins',
  ]),
];
const reference = [
  group('Commands', ['cli-reference', 'updates-and-removal', 'task-selection', 'task-discovery']),
  group('Configuration', [
    'configuration-files-and-paths', 'profile-resolution', 'overlay-resolution', 'environment-variables',
  ]),
  group('Execution', [
    'previews-and-side-effects', 'automation-and-concurrency', 'state-and-storage', 'wrapper-and-self-update',
  ]),
  group('Results', ['console-output', 'output-and-exit-codes', 'run-logs', 'path-lookup']),
];
const contribute = [
  group('Project foundations', ['contributing', 'design-decisions', 'architecture']),
  group('Making changes', ['adding-a-task', 'custom-package-recipes', 'writing-documentation']),
  group('Testing and debugging', ['testing', 'writing-tests', 'debugging', 'mutation-testing']),
  group('Verification and releases', ['pre-push-verification', 'ci-and-releases']),
];
const sectionPages = (items: DefaultTheme.SidebarItem[]): string[] =>
  items.flatMap((item) => [
    ...(item.link ? [item.link.slice(1)] : []),
    ...sectionPages(item.items ?? []),
  ]);
const sectionMatch = (items: DefaultTheme.SidebarItem[]) =>
  `^/(${sectionPages(items).filter(Boolean).join('|')})(\\.html)?$`;
// VitePress prefix-matches the rewritten Markdown path. Keep /path distinct from /path-lookup.
const sectionSidebars = (items: DefaultTheme.SidebarItem[]) =>
  Object.fromEntries(sectionPages(items).map((name) => [`/${name}.md`, items]));

export default defineConfig({
  title: siteTitle,
  description: 'Set up, customize, and maintain an Arch Linux or Windows machine with declarative configuration and a Rust CLI.',
  lang: 'en-US',
  srcDir: 'content',
  cleanUrls: true,
  rewrites: Object.fromEntries(Object.entries(pageSources).map(([name, source]) => [source, `${name}.md`])),
  outDir: 'dist',
  vite: {
    plugins: [themeStartup(), pagefindDevMiddleware(resolve(import.meta.dirname, '../dist'))],
    publicDir: resolve(import.meta.dirname, '../public'),
    // esbuild 0.28 cannot lower destructuring for Safari 14.0's implementation.
    build: { target: ['es2020', 'chrome87', 'edge88', 'firefox78', 'safari14.1'] },
  },
  appearance: 'dark',
  lastUpdated: true,
  head: [
    ['meta', { name: 'author', content: authorName }],
    ['meta', { name: 'theme-color', content: '#1a1b26' }],
    ['link', { rel: 'icon', href: '/favicon.svg', type: 'image/svg+xml' }],
    ['link', { rel: 'icon', href: '/favicon.png', type: 'image/png', sizes: '96x96' }],
    ['link', { rel: 'alternate icon', href: '/favicon.ico' }],
    ['link', { rel: 'apple-touch-icon', href: '/apple-touch-icon.png', sizes: '180x180' }],
  ],
  sitemap: {
    hostname: origin,
    transformItems: (items) => items.filter((item) => item.url === ''),
  },
  async buildEnd(site) {
    writeFileSync(resolve(site.outDir, 'sitemap-index.xml'),
      `<?xml version="1.0" encoding="UTF-8"?><sitemapindex xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><sitemap><loc>${origin}/sitemap.xml</loc></sitemap></sitemapindex>`);
    await buildPagefindIndex(site.outDir, collectSearchPages(site.srcDir, pageSources, sectionPages(tasks)));
  },
  transformPageData(page) {
    if (page.relativePath === 'index.md') page.title = 'Dotfiles by Stuart Neivandt | Arch Linux & Windows';
  },
  transformHead({ pageData }) {
    const pagePath = pageData.relativePath.replace(/\.md$/, '');
    if (pagePath === '404') {
      return [
        ['meta', { name: 'robots', content: 'noindex, nofollow' }],
        ['meta', { property: 'og:site_name', content: siteTitle }],
      ];
    }
    const isHome = pagePath === 'index';
    const canonical = origin + (isHome ? '/' : `/${pagePath}`);
    const head: HeadConfig[] = [
      ['meta', { name: 'robots', content: isHome ? 'index, follow, max-image-preview:large' : 'noindex, follow' }],
      ['link', { rel: 'canonical', href: canonical }],
      ['meta', { property: 'og:type', content: isHome ? 'website' : 'article' }],
      ['meta', { property: 'og:site_name', content: siteTitle }],
      ['meta', { property: 'og:locale', content: 'en_US' }],
      ['meta', { property: 'og:url', content: canonical }],
      ['meta', { property: 'og:title', content: pageData.title }],
      ['meta', { property: 'og:description', content: pageData.description }],
      ['meta', { property: 'og:image', content: ogImage }],
      ['meta', { property: 'og:image:secure_url', content: ogImage }],
      ['meta', { property: 'og:image:type', content: 'image/png' }],
      ['meta', { property: 'og:image:width', content: '1200' }],
      ['meta', { property: 'og:image:height', content: '630' }],
      ['meta', { property: 'og:image:alt', content: ogImageAlt }],
      ['meta', { name: 'twitter:card', content: 'summary_large_image' }],
      ['meta', { name: 'twitter:title', content: pageData.title }],
      ['meta', { name: 'twitter:description', content: pageData.description }],
      ['meta', { name: 'twitter:image', content: ogImage }],
      ['meta', { name: 'twitter:image:alt', content: ogImageAlt }],
    ];
    if (isHome) {
      head.push([
        'script',
        { type: 'application/ld+json' },
        JSON.stringify({
          '@context': 'https://schema.org',
          '@graph': [
            {
              '@type': 'WebSite',
              '@id': `${origin}/#website`,
              url: `${origin}/`,
              name: siteTitle,
              description: pageData.description,
              inLanguage: 'en-US',
              image: { '@id': heroImageId },
              author: { '@id': authorId },
              creator: { '@id': authorId },
            },
            {
              '@type': 'WebPage',
              '@id': `${origin}/#webpage`,
              url: `${origin}/`,
              name: pageData.title,
              description: pageData.description,
              inLanguage: 'en-US',
              isPartOf: { '@id': `${origin}/#website` },
              about: { '@id': `${origin}/#software` },
              primaryImageOfPage: { '@id': heroImageId },
              image: { '@id': heroImageId },
              author: { '@id': authorId },
            },
            {
              '@type': 'ImageObject',
              '@id': heroImageId,
              url: heroImage,
              contentUrl: heroImage,
              width: 512,
              height: 512,
              caption: heroImageAlt,
            },
            {
              '@type': 'SoftwareSourceCode',
              '@id': `${origin}/#software`,
              name: siteTitle,
              description: pageData.description,
              url: `${origin}/`,
              codeRepository: repositoryUrl,
              programmingLanguage: 'Rust',
              runtimePlatform: ['Arch Linux', 'Windows'],
              image: { '@id': heroImageId },
              author: { '@id': authorId },
              creator: { '@id': authorId },
            },
            {
              '@type': 'Person',
              '@id': authorId,
              name: authorName,
              alternateName: 'sneivandt',
              url: authorUrl,
              sameAs: [
                'https://github.com/sneivandt',
                'https://www.linkedin.com/in/stuartneivandt',
              ],
            },
          ],
        }),
      ]);
    }
    return head;
  },
  markdown: {
    headers: { level: [2, 3] },
    anchor: { slugify: slug },
    // Shiki's PowerShell grammar treats dashes and slashes in CLI arguments as operators.
    languages: [{
      name: 'powershell-commands',
      scopeName: 'powershell.commands',
      injectTo: ['source.powershell'],
      injectionSelector: 'L:source.powershell -string -comment',
      repository: {},
      patterns: [
        {
          match: String.raw`(?:^|(?<=[|=]))\s*(?:\.[\\/][\w.\\/-]+\.ps1|[A-Za-z]+-[\w-]+|cargo|git|python|wsl)(?=\s|$)`,
          name: 'entity.name.function.powershell',
        },
        {
          match: String.raw`(?<=\s)-(?:-[\w-]*|[A-Z][\w-]*|[a-z]\b)`,
          name: 'constant.other.option.powershell',
        },
        {
          match: String.raw`(?<=\s)[\w.][\w.:]*[\\/,-][\w.\\/:,-]+`,
          name: 'string.unquoted.argument.powershell',
        },
      ],
    }],
    codeTransformers: [{
      preprocess(_, options) {
        // GitHub Light's operator red falls below 4.5:1 on the gray code background.
        if (options.lang === 'powershell') options.colorReplacements = { '#d73a49': '#cf222e' };
      },
    }],
    config(md) {
      const linkOpen = md.renderer.rules.link_open!;
      md.renderer.rules.link_open = (tokens, index, options, env, self) => {
        const token = tokens[index];
        const href = token.attrGet('href');
        // Source links cross section folders; published routes remain flat.
        if (href) {
          token.attrSet('href', href
            .replace(/^(?:\.\.\/|\/)?(?:guides|reference|development)\/([^/?#]+\.md)([?#].*)?$/, '/$1$2')
            .replace(/^\.\.\/(index\.md)([?#].*)?$/, '/$1$2'));
        }
        return linkOpen(tokens, index, options, env, self);
      };
      const fence = md.renderer.rules.fence!;
      md.renderer.rules.fence = (tokens, index, options, env, self) => {
        const token = tokens[index];
        if (token.info.trim() === 'mermaid') {
          return `<MermaidDiagram source="${md.utils.escapeHtml(token.content)}" />`;
        }
        return fence(tokens, index, options, env, self);
      };
    },
  },
  themeConfig: {
    logo: { src: '/assets/logo.svg', alt: '' },
    nav: [
      { text: 'Guides', link: '/quickstart', activeMatch: sectionMatch(guide) },
      { text: 'Tasks', link: '/task-reference', activeMatch: sectionMatch(tasks) },
      { text: 'CLI reference', link: '/cli-reference', activeMatch: sectionMatch(reference) },
      { text: 'Development', link: '/contributing', activeMatch: sectionMatch(contribute) },
    ],
    sidebar: {
      ...sectionSidebars(tasks),
      ...sectionSidebars(reference),
      ...sectionSidebars(contribute),
      '/': guide,
    },
    outline: { level: [2, 3], label: 'On this page' },
    socialLinks: [{ icon: 'github', link: 'https://github.com/sneivandt/dotfiles' }],
    editLink: {
      pattern: ({ filePath }) => `https://github.com/sneivandt/dotfiles/edit/main/docs/content/${filePath}`,
    },
    docFooter: { prev: 'Previous page', next: 'Next page' },
    notFound: { title: 'Page not found', quote: 'The page may have moved, or the address may be incomplete.', linkText: 'Back to the docs' },
  },
});

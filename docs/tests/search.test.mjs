import assert from 'node:assert/strict';
import { readdirSync } from 'node:fs';
import { basename } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { createMarkdownRenderer } from 'vitepress';
import config from '../.vitepress/config.mts';
import { preparePagefindHtml } from '../.vitepress/search-index.mts';

const md = await createMarkdownRenderer(fileURLToPath(new URL('../content/', import.meta.url)), config.markdown);

test('section sources retain unique flat routes without the removed recipe guide', () => {
  const allSources = readdirSync(new URL('../content/', import.meta.url), { recursive: true })
    .filter((path) => path.endsWith('.md') && path !== '404.md')
    .map((path) => path.replaceAll('\\', '/'));
  assert.ok(allSources.includes('index.md'));
  const sources = allSources.filter((path) => path !== 'index.md');
  assert.equal(new Set(allSources.map((path) => basename(path))).size, allSources.length);
  assert.ok(sources.every((path) => /^(guides|reference|development)\/[^/]+\.md$/.test(path)));
  assert.deepEqual(config.rewrites, Object.fromEntries(sources.map((path) => [path, basename(path)])));
  assert.ok(!sources.some((path) => path.endsWith('/arch-package-recipes.md')));
});

test('cross-section Markdown links retain flat clean routes, anchors, and external sources', () => {
  assert.equal(config.cleanUrls, true);
  for (const [source, destination] of [
    ['../reference/cli-reference.md#command-options', '/cli-reference#command-options'],
    ['../development/contributing.md', '/contributing'],
    ['../index.md', '/'],
    ['guides/quickstart.md', '/quickstart'],
    ['quickstart.md#using-a-fork', './quickstart#using-a-fork'],
    ['#details', '#details'],
    ['https://github.com/sneivandt/dotfiles/blob/main/docs/content/index.md', 'https://github.com/sneivandt/dotfiles/blob/main/docs/content/index.md'],
  ]) {
    assert.ok(md.render(`[Link](${source})`, { cleanUrls: config.cleanUrls }).includes(`href="${destination}"`), source);
  }
});

test('PowerShell highlights whole commands, switches, and paths without splitting them at operators', () => {
  const html = md.render('```powershell\n.\\dotfiles.ps1 -n --no-git-sync -o git-hooks\nGet-Item -LiteralPath .config/git/config\n```');
  const tokens = [...html.matchAll(/<span style="([^"]+)">([^<]+)<\/span>/g)]
    .map(([, style, text]) => [text.trim(), style]);
  assert.deepEqual(tokens.map(([text]) => text), [
    '.\\dotfiles.ps1', '-n', '--no-git-sync', '-o', 'git-hooks', 'Get-Item', '-LiteralPath', '.config/git/config',
  ]);
  assert.notEqual(tokens[0][1], tokens[1][1]);
  assert.equal(tokens[1][1], tokens[2][1]);
});

test('Pagefind preparation indexes escaped descriptions in the introduction with section metadata', () => {
  const rendered = '<html><body><nav>Nav</nav><main class="main"><div class="vp-doc"><h1 id="guide">Guide</h1><p>Intro.</p><h2 id="details">Details</h2><p>Section.</p></div></main></body></html>';
  const html = preparePagefindHtml(rendered, {
    route: '/guide',
    htmlFile: 'guide.html',
    sourceFile: 'guides/guide.md',
    section: 'Guides',
    title: 'Guide',
    description: 'Find tab completion & <startup> settings.',
    searchable: true,
  });
  assert.match(html, /data-pagefind-body/);
  assert.match(html, /data-pagefind-filter="section:Guides"/);
  assert.match(html, /data-pagefind-meta="description\[content\]" content="Find tab completion &amp; &lt;startup&gt; settings\."/);
  assert.match(html, /<\/h1>\s*<p data-pagefind-weight="2">Find tab completion &amp; &lt;startup&gt; settings\.<\/p>/);
  const bodyOnly = html.slice(html.indexOf('<div class="vp-doc">'));
  assert.equal(bodyOnly.split('Find tab completion').length, 2);
  assert.ok(bodyOnly.indexOf('Find tab completion') < bodyOnly.indexOf('<h2'));
  assert.ok(!html.includes('<nav>Nav</nav>'));
  assert.match(html, /Section\./);
});

test('Pagefind preparation separates table cells and weights CLI flag definitions', () => {
  const rendered = '<html><body><main><div class="vp-doc"><h1>CLI</h1><table><thead><tr><th>Flag</th><th>Meaning</th></tr></thead><tbody><tr><td><code>--only &lt;selectors&gt;</code></td><td>Limit tasks</td></tr></tbody></table></div></main></body></html>';
  const html = preparePagefindHtml(rendered, {
    route: '/cli-reference',
    htmlFile: 'cli-reference.html',
    sourceFile: 'reference/cli-reference.md',
    section: 'CLI reference',
    title: 'Commands and flags',
    description: 'Look up dotfiles command flags.',
    searchable: true,
  });
  assert.match(html, /<\/th> <th/);
  assert.match(html, /<\/td> <td/);
  assert.match(html, /<code data-pagefind-weight="6">--only &lt;selectors&gt;<\/code>/);
  assert.match(html, /data-pagefind-meta="flags\[content\]" content="--only"/);
});

test('Pagefind preparation indexes home-layout pages without a Markdown H1', () => {
  const rendered = '<html><body><div class="VPHome"><div class="vp-doc container"><h2 id="about">About</h2><p>Intro copy.</p></div><div class="site-footer">Footer</div></div></body></html>';
  const html = preparePagefindHtml(rendered, {
    route: '/',
    htmlFile: 'index.html',
    sourceFile: 'index.md',
    section: 'Overview',
    title: 'About this project',
    description: 'Personal Arch Linux & Windows dotfiles.',
    searchable: true,
  });
  assert.match(html, /<h1 id="overview">About this project<\/h1>\n<p data-pagefind-weight="2">Personal Arch Linux &amp; Windows dotfiles\.<\/p>/);
  assert.match(html, /Intro copy\./);
  assert.ok(!html.includes('Footer'));
});

test('Pagefind preparation skips opt-out pages and rejects missing descriptions', () => {
  assert.equal(preparePagefindHtml('<html><body><main><h1>Not indexed</h1></main></body></html>', {
    route: '/hidden',
    htmlFile: 'hidden.html',
    sourceFile: 'hidden.md',
    section: 'Guides',
    title: 'Hidden',
    description: '',
    searchable: false,
  }), '');
  assert.throws(() => preparePagefindHtml('<html><body><main><h1>Missing</h1></main></body></html>', {
    route: '/missing',
    htmlFile: 'missing.html',
    sourceFile: 'missing.md',
    section: 'Guides',
    title: 'Missing',
    description: '',
    searchable: true,
  }), /missing\.md: search requires a nonempty page description/);
});

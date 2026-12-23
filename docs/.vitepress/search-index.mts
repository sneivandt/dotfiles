import { readFileSync } from 'node:fs';
import { readFile, stat } from 'node:fs/promises';
import { extname, resolve, sep } from 'node:path';
import type { Plugin } from 'vite';
import * as pagefind from 'pagefind';

export type SearchSection = 'Guides' | 'Tasks' | 'CLI reference' | 'Development' | 'Overview';

export interface SearchPageMeta {
  route: string;
  htmlFile: string;
  sourceFile: string;
  section: SearchSection;
  title: string;
  description: string;
  searchable: boolean;
}

const sectionWeights: Record<SearchSection, string> = {
  Guides: '1.5',
  Tasks: '1.1',
  'CLI reference': '1.1',
  Overview: '1.0',
  Development: '0.65',
};

const pagefindMimeTypes: Record<string, string> = {
  '.js': 'text/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.wasm': 'application/wasm',
  '.css': 'text/css; charset=utf-8',
};

export function escapeHtml(value: string): string {
  return value
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

export function parseFrontmatter(source: string): Record<string, string> {
  const match = source.match(/^---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)/);
  if (!match) return {};
  const fields: Record<string, string> = {};
  for (const line of match[1].split(/\r?\n/)) {
    const entry = line.match(/^([A-Za-z0-9_-]+):\s*(.*)$/);
    if (!entry) continue;
    const key = entry[1];
    const value = entry[2].trim().replace(/^(['"])(.*)\1$/, '$2');
    fields[key] = value;
  }
  return fields;
}

function extractMainContent(renderedHtml: string, isHome: boolean): string {
  if (isHome) {
    const start = renderedHtml.indexOf('<div class="vp-doc');
    if (start !== -1) {
      const footer = renderedHtml.indexOf('<div class="site-footer', start);
      return footer !== -1 ? renderedHtml.slice(start, footer) : renderedHtml.slice(start);
    }
  }
  const mainMatch = renderedHtml.match(/<main\b[^>]*>([\s\S]*?)<\/main>/i);
  if (mainMatch) return mainMatch[1];
  const bodyMatch = renderedHtml.match(/<body\b[^>]*>([\s\S]*?)<\/body>/i);
  return bodyMatch ? bodyMatch[1] : renderedHtml;
}

function enhanceStructuredHtml(bodyHtml: string, flags: Set<string>): string {
  // Insert spaces between adjacent table cells so Pagefind excerpts never glue
  // adjacent headers/values together, and boost CLI flag definitions in the
  // first column of reference tables so queries like `--only` or `--dry-run`
  // surface CLI reference entries over passing prose mentions.
  return bodyHtml
    .replace(/<\/(th|td)><(th|td)\b/gi, '</$1> <$2')
    .replace(
      /(<tr\b[^>]*>\s*<td\b[^>]*>)([\s\S]*?)(<\/td>)/gi,
      (_match, open: string, cell: string, close: string) => {
        if (!/<code>--?[A-Za-z0-9]/.test(cell)) return `${open}${cell}${close}`;
        const weighted = cell.replace(
          /<code>(--?[A-Za-z0-9][^<]*)<\/code>/g,
          (_, value: string) => {
            flags.add(value.split(/\s/, 1)[0]);
            return `<code data-pagefind-weight="6">${value}</code>`;
          },
        );
        return `${open}${weighted}${close}`;
      },
    );
}

export function preparePagefindHtml(renderedHtml: string, meta: SearchPageMeta): string {
  if (!meta.searchable) return '';
  if (!meta.description.trim()) {
    throw new Error(`${meta.sourceFile}: search requires a nonempty page description`);
  }

  const isHome = meta.route === '/';
  const flags = new Set<string>();
  const rawBody = enhanceStructuredHtml(extractMainContent(renderedHtml, isHome), flags);
  const summary = `<p data-pagefind-weight="2">${escapeHtml(meta.description)}</p>`;
  const bodyWithSummary = /<h1\b[^>]*>[\s\S]*?<\/h1>/i.test(rawBody)
    ? rawBody.replace(/<h1\b[^>]*>[\s\S]*?<\/h1>/i, (heading) => `${heading}\n${summary}`)
    : `<h1 id="overview">${escapeHtml(meta.title)}</h1>\n${summary}\n${rawBody}`;

  const filterTag = meta.section === 'Overview'
    ? ''
    : `<span data-pagefind-filter="section:${escapeHtml(meta.section)}"></span>\n`;
  const weight = sectionWeights[meta.section];

  return `<!DOCTYPE html>
<html lang="en">
<head><meta charset="utf-8"><title>${escapeHtml(meta.title)}</title></head>
<body>
<article data-pagefind-body data-pagefind-weight="${weight}">
<meta data-pagefind-meta="title[content]" content="${escapeHtml(meta.title)}">
<meta data-pagefind-meta="section[content]" content="${escapeHtml(meta.section)}">
<meta data-pagefind-meta="description[content]" content="${escapeHtml(meta.description)}">
<meta data-pagefind-meta="flags[content]" content="${escapeHtml([...flags].join(' '))}">
${filterTag}${bodyWithSummary}
</article>
</body>
</html>`;
}

export function collectSearchPages(
  contentDir: string,
  pageSources: Record<string, string>,
  taskPages: string[],
): SearchPageMeta[] {
  const entries: Array<[string, string, SearchSection]> = [
    ['index', 'index.md', 'Overview'],
    ...Object.entries(pageSources).map(([name, source]): [string, string, SearchSection] => {
      if (taskPages.includes(name)) return [name, source, 'Tasks'];
      if (source.startsWith('guides/')) return [name, source, 'Guides'];
      if (source.startsWith('reference/')) return [name, source, 'CLI reference'];
      return [name, source, 'Development'];
    }),
  ];

  return entries.map(([name, sourceFile, section]) => {
    const source = readFileSync(resolve(contentDir, sourceFile), 'utf8');
    const fm = parseFrontmatter(source);
    return {
      route: name === 'index' ? '/' : `/${name}`,
      htmlFile: `${name}.html`,
      sourceFile,
      section,
      title: fm.title ?? name,
      description: fm.description ?? '',
      searchable: fm.search !== 'false',
    };
  });
}

export async function buildPagefindIndex(
  outDir: string,
  pages: SearchPageMeta[],
): Promise<void> {
  const { index, errors } = await pagefind.createIndex({
    forceLanguage: 'en',
    excludeSelectors: ['.header-anchor', 'button.copy', 'span.lang', '.mermaid'],
  });
  if (!index || errors.length > 0) {
    await pagefind.close();
    throw new Error(`Pagefind createIndex failed: ${errors.join('; ')}`);
  }

  try {
    for (const meta of pages) {
      if (!meta.searchable) continue;
      const renderedHtml = readFileSync(resolve(outDir, meta.htmlFile), 'utf8');
      const content = preparePagefindHtml(renderedHtml, meta);
      const added = await index.addHTMLFile({ url: meta.route, content });
      if (added.errors.length > 0) {
        throw new Error(`Pagefind failed to index ${meta.route}: ${added.errors.join('; ')}`);
      }
    }

    const written = await index.writeFiles({ outputPath: resolve(outDir, 'pagefind') });
    if (written.errors.length > 0) {
      throw new Error(`Pagefind writeFiles failed: ${written.errors.join('; ')}`);
    }
  } finally {
    await pagefind.close();
  }
}

export function pagefindDevMiddleware(distDir: string): Plugin {
  const pagefindDir = resolve(distDir, 'pagefind');
  return {
    name: 'pagefind-dev-middleware',
    configureServer(server) {
      server.middlewares.use(async (req, res, next) => {
        const rawUrl = req.url?.split('?')[0];
        if (!rawUrl?.startsWith('/pagefind/')) {
          next();
          return;
        }
        const relative = rawUrl.slice('/pagefind/'.length);
        const filePath = resolve(pagefindDir, relative);
        if (!filePath.startsWith(`${pagefindDir}${sep}`)) {
          res.statusCode = 403;
          res.end();
          return;
        }
        try {
          const info = await stat(filePath);
          if (!info.isFile()) {
            next();
            return;
          }
          const body = await readFile(filePath);
          res.setHeader(
            'content-type',
            pagefindMimeTypes[extname(filePath).toLowerCase()] ?? 'application/octet-stream',
          );
          res.setHeader('cache-control', 'no-cache');
          res.end(body);
        } catch {
          next();
        }
      });
    },
  };
}

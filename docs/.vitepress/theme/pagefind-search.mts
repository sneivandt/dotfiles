import { onScopeDispose, ref, watch } from 'vue';

type SectionFilter = 'All' | 'Guides' | 'Reference' | 'Development';

interface PagefindSubResult {
  title: string;
  url: string;
  excerpt: string;
}

interface PagefindResultData {
  url: string;
  excerpt: string;
  meta: {
    title?: string;
    section?: string;
    description?: string;
    flags?: string;
  };
  sub_results?: PagefindSubResult[];
}

interface PagefindRawResult {
  data: () => Promise<PagefindResultData>;
}

interface PagefindSearchResponse {
  results: PagefindRawResult[];
  filters: Record<string, Record<string, number>>;
}

interface PagefindApi {
  init?: () => Promise<void>;
  filters?: () => Promise<unknown>;
  options?: (opts: Record<string, unknown>) => Promise<void>;
  search: (
    query: string,
    options?: { filters?: Record<string, string | string[]> },
  ) => Promise<PagefindSearchResponse>;
}

interface DisplaySubResult {
  url: string;
  title: string;
  excerpt: string;
  isPageRoot: boolean;
}

interface DisplayGroup {
  url: string;
  title: string;
  section: string;
  items: DisplaySubResult[];
}

export const SECTIONS: readonly SectionFilter[] = ['All', 'Guides', 'Reference', 'Development'];
const PAGE_SIZE = 12;

const QUERY_STOPWORDS = new Set([
  'a', 'an', 'the', 'how', 'to', 'do', 'does', 'did', 'i', 'we', 'you', 'my',
  'can', 'what', 'which', 'where', 'when', 'why', 'is', 'are', 'be', 'in',
  'on', 'of', 'for', 'with', 'from', 'at', 'by', 'about', 'it', 'this', 'that',
]);

function normalizeSearchQuery(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.includes('"')) return trimmed;
  const tokens = trimmed.replace(/\?$/, '').split(/\s+/);
  const meaningful = tokens.filter(
    (token, index) => !QUERY_STOPWORDS.has(token.toLowerCase())
      || /^(dot|dotfiles)$/i.test(tokens[index - 1] ?? ''),
  );
  return meaningful.length > 0 ? meaningful.join(' ') : trimmed;
}

function normalizeUrl(rawUrl: string): string {
  const [pathPart, hashPart] = rawUrl.split('#');
  let cleanPath = pathPart.replace(/\/index\.html$/, '/').replace(/\.html$/, '');
  if (!cleanPath.startsWith('/')) cleanPath = `/${cleanPath}`;
  if (cleanPath.length > 1 && cleanPath.endsWith('/')) cleanPath = cleanPath.slice(0, -1);
  return hashPart ? `${cleanPath}#${hashPart}` : cleanPath;
}

function buildDisplayGroup(data: PagefindResultData, text: string): DisplayGroup {
  const pageUrl = normalizeUrl(data.url);
  const pageTitle = (data.meta.title ?? '').trim() || pageUrl;
  const section = (data.meta.section ?? '').trim();
  const subResults = [...(data.sub_results ?? [])];
  if (definesFlag(data, text)) {
    // Pagefind can match the word "only" well before the --only definition.
    const mentionsFlag = (sub: PagefindSubResult) =>
      sub.excerpt.replace(/<\/?mark>/g, '').split(/\s+/).includes(text);
    subResults.sort((a, b) => Number(mentionsFlag(b)) - Number(mentionsFlag(a)));
  }

  const items: DisplaySubResult[] = [];
  const seenUrls = new Set<string>();

  for (const sub of subResults) {
    if (items.length >= 3) break;
    const subUrl = normalizeUrl(sub.url);
    if (seenUrls.has(subUrl)) continue;
    seenUrls.add(subUrl);
    const subTitle = sub.title.trim();
    const isPageRoot = !subUrl.includes('#') || subTitle.toLowerCase() === pageTitle.toLowerCase();
    items.push({
      url: subUrl,
      title: isPageRoot ? pageTitle : subTitle,
      excerpt: sub.excerpt,
      isPageRoot,
    });
  }

  if (items.length === 0) {
    items.push({
      url: pageUrl,
      title: pageTitle,
      excerpt: data.excerpt || data.meta.description || '',
      isPageRoot: true,
    });
  }

  return { url: pageUrl, title: pageTitle, section, items };
}

function definesFlag({ meta }: PagefindResultData, text: string): boolean {
  return meta.section === 'Reference' && (meta.flags ?? '').split(' ').includes(text);
}

export function usePagefindSearch(
  siteBase: () => string,
  importIndex: (url: string) => Promise<PagefindApi> = (url) => import(/* @vite-ignore */ url),
) {
  const query = ref('');
  const activeSection = ref<SectionFilter>('All');
  const groups = ref<DisplayGroup[]>([]);
  const sectionCounts = ref<Record<string, number>>({});
  const totalMatches = ref(0);
  const isSearching = ref(false);
  const loadError = ref('');

  let pagefindPromise: Promise<PagefindApi> | null = null;
  let debounceTimer: ReturnType<typeof setTimeout> | undefined;
  let searchSequence = 0;
  let remaining: PagefindRawResult[] = [];

  async function preload(): Promise<PagefindApi> {
    if (!pagefindPromise) {
      const base = siteBase().replace(/\/?$/, '/');
      const url = `${base}pagefind/pagefind.js`;
      pagefindPromise = importIndex(url)
        .then(async (api) => {
          if (api.options) {
            await api.options({
              ranking: {
                termFrequency: 0.7,
                pageLength: 0.25,
                termSaturation: 1.2,
                termSimilarity: 4.0,
              },
            });
          }
          if (api.init) await api.init();
          // Pagefind only reports counts for filters it has loaded.
          await api.filters?.();
          return api;
        })
        .catch((error) => {
          pagefindPromise = null;
          throw error;
        });
    }
    return pagefindPromise;
  }

  function cancelPendingSearch() {
    if (debounceTimer !== undefined) {
      clearTimeout(debounceTimer);
      debounceTimer = undefined;
    }
    return ++searchSequence;
  }

  async function runSearch(sequence: number, text: string, section: SectionFilter) {
    try {
      const api = await preload();
      if (sequence !== searchSequence) return;

      const unfiltered = await api.search(text);
      if (sequence !== searchSequence) return;

      const activeResponse = section === 'All'
        ? unfiltered
        : await api.search(text, { filters: { section } });
      if (sequence !== searchSequence) return;

      const loaded = await Promise.all(activeResponse.results.slice(0, PAGE_SIZE).map((result) => result.data()));
      if (sequence !== searchSequence) return;

      // Prefer explicit definitions to incidental mentions and prefix matches.
      if (/^--?[a-z0-9-]+$/i.test(text)) {
        loaded.sort((a, b) => Number(definesFlag(b, text)) - Number(definesFlag(a, text)));
      } else if (/^dot [a-z-]+$/i.test(text)) {
        const command = new RegExp(`\\b${text}\\b`, 'i');
        const priority = ({ meta }: PagefindResultData) =>
          command.test(meta.description ?? '') ? (meta.section === 'Guides' ? 2 : 1) : 0;
        loaded.sort((a, b) => priority(b) - priority(a));
      }

      sectionCounts.value = { All: unfiltered.results.length, ...(unfiltered.filters.section ?? {}) };
      totalMatches.value = activeResponse.results.length;
      remaining = activeResponse.results.slice(PAGE_SIZE);
      groups.value = loaded.map((data) => buildDisplayGroup(data, text));
    } catch (error) {
      if (sequence !== searchSequence) return;
      groups.value = [];
      totalMatches.value = 0;
      sectionCounts.value = {};
      loadError.value = 'Search is unavailable. Try again or browse the section menu.';
      console.error(error);
    } finally {
      if (sequence === searchSequence) isSearching.value = false;
    }
  }

  async function showMore() {
    if (isSearching.value || !remaining.length) return;
    const sequence = searchSequence;
    isSearching.value = true;
    loadError.value = '';
    try {
      const loaded = await Promise.all(remaining.slice(0, PAGE_SIZE).map((result) => result.data()));
      if (sequence !== searchSequence) return;
      const text = normalizeSearchQuery(query.value);
      groups.value.push(...loaded.map((data) => buildDisplayGroup(data, text)));
      remaining = remaining.slice(PAGE_SIZE);
    } catch (error) {
      if (sequence !== searchSequence) return;
      loadError.value = 'Could not load more results. Try again.';
      console.error(error);
    } finally {
      if (sequence === searchSequence) isSearching.value = false;
    }
  }

  function scheduleSearch(immediate = false) {
    // Invalidate old responses as soon as input changes, including during the debounce.
    const sequence = cancelPendingSearch();
    const text = normalizeSearchQuery(query.value);
    const section = activeSection.value;
    remaining = [];
    loadError.value = '';
    if (!text) {
      groups.value = [];
      sectionCounts.value = {};
      totalMatches.value = 0;
      isSearching.value = false;
      return;
    }

    isSearching.value = true;
    if (immediate) {
      void runSearch(sequence, text, section);
      return;
    }

    debounceTimer = setTimeout(() => {
      debounceTimer = undefined;
      void runSearch(sequence, text, section);
    }, 110);
  }

  function resetSearch() {
    query.value = '';
    activeSection.value = 'All';
  }

  watch(query, () => scheduleSearch(), { flush: 'sync' });
  watch(activeSection, () => scheduleSearch(true), { flush: 'sync' });
  onScopeDispose(cancelPendingSearch);

  return {
    query, activeSection, groups, sectionCounts, totalMatches, isSearching, loadError,
    preload, scheduleSearch, resetSearch, showMore,
  };
}

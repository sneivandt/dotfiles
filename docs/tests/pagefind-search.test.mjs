import assert from 'node:assert/strict';
import { setImmediate } from 'node:timers/promises';
import test from 'node:test';
import { effectScope, watch } from 'vue';
import { usePagefindSearch } from '../.vitepress/theme/pagefind-search.mts';

test('a superseded response cannot replace results while new input is debounced', async (t) => {
  const scope = effectScope();
  t.after(() => scope.stop());
  const oldDataRequested = Promise.withResolvers();
  const oldData = Promise.withResolvers();
  const calls = [];
  const search = scope.run(() => usePagefindSearch(() => '/docs', async (url) => {
    assert.equal(url, '/docs/pagefind/pagefind.js');
    return {
      async search(query) {
        calls.push(query);
        if (query === 'old query') {
          return {
            filters: {},
            results: [{ data() { oldDataRequested.resolve(); return oldData.promise; } }],
          };
        }
        return {
          filters: { section: { Guides: 1 } },
          results: [{
            async data() {
              return {
                url: '/clipboard.html',
                meta: { title: 'Clipboard', section: 'Guides' },
                sub_results: [
                  { title: 'Using WSL', url: '/clipboard.html#wsl', excerpt: 'Copy text' },
                  { title: 'Using WSL', url: '/clipboard#wsl', excerpt: 'Duplicate' },
                ],
              };
            },
          }],
        };
      },
    };
  }));

  const newResults = Promise.withResolvers();
  scope.run(() => watch(search.groups, (groups) => {
    if (groups[0]?.title === 'Clipboard') newResults.resolve(groups);
  }));
  search.query.value = 'old query';
  search.scheduleSearch(true);
  await oldDataRequested.promise;

  search.query.value = 'How do I copy text from WSL?';
  oldData.resolve({ url: '/old.html', meta: { title: 'Old' }, excerpt: '' });
  await setImmediate();
  assert.deepEqual(search.groups.value, []);
  assert.deepEqual(search.sectionCounts.value, {});
  assert.equal(search.totalMatches.value, 0);
  assert.equal(search.isSearching.value, true);

  const groups = await newResults.promise;
  assert.deepEqual(calls, ['old query', 'copy text WSL?']);
  assert.deepEqual(search.sectionCounts.value, { All: 1, Guides: 1 });
  assert.equal(search.totalMatches.value, 1);
  assert.equal(search.isSearching.value, false);
  assert.deepEqual(groups[0].items, [{
    url: '/clipboard#wsl', title: 'Using WSL', excerpt: 'Copy text', isPageRoot: false,
  }]);
});

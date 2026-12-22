<script setup lang="ts">
import { useData, useRouter } from 'vitepress';
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';

import { SECTIONS, usePagefindSearch } from './pagefind-search.mts';

interface FlatOption {
  url: string;
  groupIndex: number;
  itemIndex: number;
}

const { site } = useData();
const router = useRouter();

const isOpen = ref(false);
const {
  query, activeSection, groups, sectionCounts, totalMatches, isSearching, loadError,
  preload, scheduleSearch, resetSearch, showMore,
} = usePagefindSearch(() => site.value.base);
const selectedIndex = ref(-1);

const triggerRef = ref<HTMLButtonElement>();
const modalRef = ref<HTMLElement>();
const inputRef = ref<HTMLInputElement>();
const resultsRef = ref<HTMLElement>();

let lastOutsideFocus: HTMLElement | null = null;

const flatOptions = computed<FlatOption[]>(() => {
  const options: FlatOption[] = [];
  groups.value.forEach((group, groupIndex) => {
    group.items.forEach((item, itemIndex) => {
      options.push({ url: item.url, groupIndex, itemIndex });
    });
  });
  return options;
});

function optionIndexOf(groupIndex: number, itemIndex: number): number {
  let index = 0;
  for (let g = 0; g < groupIndex; g++) {
    index += groups.value[g].items.length;
  }
  return index + itemIndex;
}

watch(groups, () => {
  selectedIndex.value = flatOptions.value.length > 0 ? 0 : -1;
  if (resultsRef.value) resultsRef.value.scrollTop = 0;
});

async function revealMore() {
  const start = groups.value.length;
  await showMore();
  await nextTick();
  if (groups.value.length > start) {
    resultsRef.value?.querySelectorAll<HTMLElement>('.pf-group-title')[start]?.focus();
  }
}

function openModal(opener?: HTMLElement | null) {
  if (isOpen.value) return;
  const active = opener ?? (document.activeElement instanceof HTMLElement ? document.activeElement : null);
  lastOutsideFocus = active && active !== document.body ? active : (triggerRef.value ?? null);
  isOpen.value = true;
  document.documentElement.classList.add('pagefind-modal-open');
  void preload().catch(() => {});
  void nextTick(() => {
    inputRef.value?.focus();
    inputRef.value?.select();
    if (query.value.trim()) scheduleSearch(true);
  });
}

function closeModal(restoreFocus = true) {
  if (!isOpen.value) return;
  isOpen.value = false;
  document.documentElement.classList.remove('pagefind-modal-open');
  if (restoreFocus) {
    const target = lastOutsideFocus?.isConnected ? lastOutsideFocus : triggerRef.value;
    void nextTick(() => {
      target?.focus();
    });
  }
}

function navigateTo(url: string) {
  closeModal(false);
  resetSearch();
  void router.go(url);
}

function resetQuery() {
  resetSearch();
  void nextTick(() => inputRef.value?.focus());
}

function scrollSelectedIntoView() {
  void nextTick(() => {
    const el = resultsRef.value?.querySelector<HTMLElement>('.pf-item.selected');
    el?.scrollIntoView({ block: 'nearest' });
  });
}

function getFocusableElements(): HTMLElement[] {
  if (!modalRef.value) return [];
  return Array.from(
    modalRef.value.querySelectorAll<HTMLElement>(
      'a[href], button:not([disabled]), input:not([disabled]), [tabindex]:not([tabindex="-1"])',
    ),
  ).filter((el) => el.offsetParent !== null);
}

function isEditingContent(event: KeyboardEvent): boolean {
  const target = event.target;
  if (!(target instanceof HTMLElement)) return false;
  return (
    target.isContentEditable ||
    target.tagName === 'INPUT' ||
    target.tagName === 'SELECT' ||
    target.tagName === 'TEXTAREA'
  );
}

function onGlobalKeyDown(event: KeyboardEvent) {
  if ((event.key.toLowerCase() === 'k' && (event.metaKey || event.ctrlKey))) {
    event.preventDefault();
    if (isOpen.value) {
      closeModal(true);
    } else {
      openModal();
    }
    return;
  }

  if (!isOpen.value && event.key === '/' && !event.ctrlKey && !event.metaKey && !event.altKey && !isEditingContent(event)) {
    event.preventDefault();
    openModal();
    return;
  }

  if (!isOpen.value) return;

  if (event.key === 'Escape') {
    event.preventDefault();
    event.stopPropagation();
    closeModal(true);
    return;
  }

  if (event.key === 'Tab') {
    const focusable = getFocusableElements();
    if (focusable.length === 0) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
    return;
  }

  if (event.target !== inputRef.value || event.isComposing || isSearching.value) return;

  if (event.key === 'ArrowDown') {
    const count = flatOptions.value.length;
    if (count === 0) return;
    event.preventDefault();
    selectedIndex.value = (selectedIndex.value + 1) % count;
    scrollSelectedIntoView();
    return;
  }

  if (event.key === 'ArrowUp') {
    const count = flatOptions.value.length;
    if (count === 0) return;
    event.preventDefault();
    selectedIndex.value = selectedIndex.value <= 0 ? count - 1 : selectedIndex.value - 1;
    scrollSelectedIntoView();
    return;
  }

  if (event.key === 'Enter') {
    const active = flatOptions.value[selectedIndex.value];
    if (active) {
      event.preventDefault();
      navigateTo(active.url);
    }
  }
}

onMounted(() => {
  window.addEventListener('keydown', onGlobalKeyDown, true);
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onGlobalKeyDown, true);
  document.documentElement.classList.remove('pagefind-modal-open');
});
</script>

<template>
  <div class="PagefindNavSearch">
    <div id="doc-search">
      <button
        ref="triggerRef"
        type="button"
        class="pf-trigger"
        aria-label="Search"
        aria-haspopup="dialog"
        :aria-expanded="isOpen ? 'true' : 'false'"
        @click="openModal(triggerRef)"
      >
        <span class="pf-trigger-inner">
          <svg class="pf-trigger-icon" viewBox="0 0 20 20" fill="none" aria-hidden="true">
            <path
              d="m14.386 14.386 4.088 4.088-4.088-4.088A7.533 7.533 0 1 1 3.733 3.733a7.533 7.533 0 0 1 10.653 10.653z"
              stroke="currentColor"
              stroke-width="1.6"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
          </svg>
          <span class="pf-trigger-text">Search</span>
        </span>
        <span class="pf-trigger-keys" aria-hidden="true">
          <kbd class="pf-key pf-key-mod"></kbd>
          <kbd class="pf-key">K</kbd>
        </span>
      </button>
    </div>

    <Teleport to="body">
      <div
        v-if="isOpen"
        ref="modalRef"
        class="PagefindSearchBox"
        role="dialog"
        aria-modal="true"
        aria-labelledby="pagefind-search-label"
      >
        <div class="pf-backdrop" @click="closeModal(true)" />
        <div class="pf-shell">
          <form class="pf-search-bar" @submit.prevent>
            <label id="pagefind-search-label" for="pagefind-search-input" class="pf-bar-icon">
              <span class="pf-sr-only">Search documentation</span>
              <svg viewBox="0 0 20 20" fill="none" aria-hidden="true">
                <path
                  d="m14.386 14.386 4.088 4.088-4.088-4.088A7.533 7.533 0 1 1 3.733 3.733a7.533 7.533 0 0 1 10.653 10.653z"
                  stroke="currentColor"
                  stroke-width="1.6"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
            </label>

            <input
              id="pagefind-search-input"
              ref="inputRef"
              v-model="query"
              class="pf-input"
              type="search"
              placeholder="Search docs…"
              autocomplete="off"
              autocapitalize="off"
              autocorrect="off"
              spellcheck="false"
              maxlength="128"
              :aria-activedescendant="selectedIndex >= 0 ? `pf-option-${selectedIndex}` : undefined"
              :aria-controls="flatOptions.length ? 'pf-results-list' : undefined"
            />

            <button
              v-if="query.length > 0"
              type="button"
              class="pf-icon-btn"
              title="Clear search"
              aria-label="Clear search"
              @click="resetQuery"
            >
              <svg viewBox="0 0 20 20" fill="none" aria-hidden="true">
                <path d="M5 5l10 10M15 5L5 15" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" />
              </svg>
            </button>

            <button
              type="button"
              class="pf-icon-btn pf-close-btn"
              title="Close search"
              aria-label="Close search"
              @click="closeModal(true)"
            >
              <span class="pf-esc-label">Esc</span>
            </button>
          </form>

          <div class="pf-filters" role="group" aria-label="Filter by section">
            <button
              v-for="section in SECTIONS"
              :key="section"
              type="button"
              class="pf-filter-pill"
              :class="{ active: activeSection === section }"
              :aria-pressed="activeSection === section ? 'true' : 'false'"
              @click="activeSection = section"
            >
              <span>{{ section }}</span>
              <span v-if="query.trim() && sectionCounts[section] !== undefined" class="pf-filter-count">
                {{ sectionCounts[section] }}
              </span>
            </button>
          </div>

          <div ref="resultsRef" class="pf-body">
            <p v-if="loadError && !groups.length" class="pf-status" role="alert">{{ loadError }}</p>

            <div v-else-if="!query.trim()" class="pf-empty">
              <p class="pf-empty-title">Search guides, CLI flags, tasks, and contributor docs.</p>
              <div class="pf-suggestions">
                <button
                  v-for="sample in ['symlinks', '--dry-run', 'private overlays', 'packages.toml']"
                  :key="sample"
                  type="button"
                  class="pf-suggestion"
                  @click="query = sample; inputRef?.focus()"
                >
                  {{ sample }}
                </button>
              </div>
            </div>

            <p v-else-if="isSearching && groups.length === 0" class="pf-status">Searching…</p>

            <div v-else-if="groups.length === 0" class="pf-empty" role="status">
              <p class="pf-empty-title">
                No results for <strong>“{{ query.trim() }}”</strong>
                <template v-if="activeSection !== 'All'"> in {{ activeSection }}</template>.
              </p>
              <button
                v-if="activeSection !== 'All'"
                type="button"
                class="pf-suggestion"
                @click="activeSection = 'All'"
              >
                Search all sections
              </button>
              <p v-else>Try fewer words, an app name, or a command such as <code>dot log</code>.</p>
            </div>

            <div
              v-else
              id="pf-results-list"
              class="pf-groups"
              role="listbox"
              aria-label="Search results"
            >
              <div v-for="(group, gIdx) in groups" :key="group.url" class="pf-group">
                <div class="pf-group-header">
                  <a
                    :href="group.url"
                    class="pf-group-title"
                    @click.prevent="navigateTo(group.url)"
                  >
                    {{ group.title }}
                  </a>
                  <span v-if="group.section" class="pf-section-badge">{{ group.section }}</span>
                </div>

                <ul class="pf-group-items">
                  <li v-for="(item, iIdx) in group.items" :key="item.url" role="none">
                    <a
                      :id="`pf-option-${optionIndexOf(gIdx, iIdx)}`"
                      :href="item.url"
                      role="option"
                      class="pf-item result"
                      :class="{ selected: selectedIndex === optionIndexOf(gIdx, iIdx) }"
                      :aria-selected="selectedIndex === optionIndexOf(gIdx, iIdx) ? 'true' : 'false'"
                      @mouseenter="selectedIndex = optionIndexOf(gIdx, iIdx)"
                      @focus="selectedIndex = optionIndexOf(gIdx, iIdx)"
                      @click.prevent="navigateTo(item.url)"
                    >
                      <span v-if="!item.isPageRoot" class="pf-item-heading">
                        <span class="pf-hash" aria-hidden="true">#</span>
                        {{ item.title }}
                      </span>
                      <span class="pf-excerpt" v-html="item.excerpt" />
                    </a>
                  </li>
                </ul>
              </div>
            </div>
            <div v-if="groups.length && groups.length < totalMatches" class="pf-more">
              <p v-if="loadError" role="alert">{{ loadError }}</p>
              <button type="button" class="pf-suggestion" :disabled="isSearching" @click="revealMore">
                {{ isSearching ? 'Searching…' : 'Show more results' }}
              </button>
            </div>
          </div>

          <div class="pf-footer">
            <ul class="pf-hints" aria-hidden="true">
              <li><kbd>↑</kbd><kbd>↓</kbd> to navigate</li>
              <li><kbd>↵</kbd> to select</li>
              <li><kbd>Esc</kbd> to close</li>
            </ul>
            <span class="pf-total" role="status">
              <template v-if="query.trim() && !isSearching && totalMatches">
                <template v-if="groups.length < totalMatches">{{ groups.length }} of </template>
                {{ totalMatches }} {{ totalMatches === 1 ? 'page' : 'pages' }}
              </template>
            </span>
          </div>
        </div>
      </div>
    </Teleport>
  </div>
</template>

<style>
html.pagefind-modal-open {
  overflow: hidden;
}

.VPNavBarSearch:empty {
  display: none;
}

.PagefindNavSearch {
  display: flex;
  align-items: center;
}

@media (min-width: 768px) {
  .PagefindNavSearch {
    flex-grow: 1;
    padding-left: 24px;
  }
}

@media (min-width: 960px) {
  .PagefindNavSearch {
    padding-left: 32px;
  }
}

.pf-trigger {
  display: flex;
  justify-content: center;
  align-items: center;
  margin: 0;
  padding: 0;
  width: 48px;
  height: 55px;
  background: transparent;
  border: 0;
  color: var(--vp-c-text-1);
  cursor: pointer;
  transition: border-color 0.25s;
}

.pf-trigger:focus-visible {
  outline: 2px solid var(--vp-c-brand-1);
  outline-offset: 2px;
}

@media (min-width: 768px) {
  .pf-trigger {
    justify-content: flex-start;
    border: 1px solid transparent;
    border-radius: 8px;
    padding: 0 10px 0 12px;
    width: auto;
    height: 40px;
    background-color: var(--vp-c-bg-alt);
  }

  .pf-trigger:hover {
    border-color: var(--vp-c-brand-1);
  }
}

.pf-trigger-inner {
  display: flex;
  align-items: center;
}

.pf-trigger-icon {
  width: 16px;
  height: 16px;
  color: var(--vp-c-text-1);
}

@media (min-width: 768px) {
  .pf-trigger-icon {
    margin-right: 8px;
    width: 14px;
    height: 14px;
    color: var(--vp-c-text-2);
  }

  .pf-trigger:hover .pf-trigger-icon {
    color: var(--vp-c-text-1);
  }
}

.pf-trigger-text {
  display: none;
  padding-right: 16px;
  font-size: 13px;
  font-weight: 500;
  color: var(--vp-c-text-2);
  transition: color 0.2s;
}

.pf-trigger:hover .pf-trigger-text {
  color: var(--vp-c-text-1);
}

@media (min-width: 768px) {
  .pf-trigger-text {
    display: inline-block;
  }
}

.pf-trigger-keys {
  display: none;
  align-items: center;
}

@media (min-width: 768px) {
  .pf-trigger-keys {
    display: flex;
  }
}

.pf-key {
  display: inline-block;
  border: 1px solid var(--vp-c-divider);
  border-right: none;
  border-radius: 4px 0 0 4px;
  padding: 0 2px 0 6px;
  height: 22px;
  line-height: 20px;
  font-family: var(--vp-font-family-base);
  font-size: 12px;
  font-weight: 500;
  color: var(--vp-c-text-2);
}

.pf-key + .pf-key {
  border-left: none;
  border-right: 1px solid var(--vp-c-divider);
  border-radius: 0 4px 4px 0;
  padding: 0 6px 0 2px;
}

.pf-key-mod::after {
  content: 'Ctrl';
}

.mac .pf-key-mod::after {
  content: '⌘';
}

.PagefindSearchBox {
  position: fixed;
  inset: 0;
  z-index: 200;
  display: flex;
  justify-content: center;
  align-items: flex-start;
  padding: 64px 16px 24px;
}

.pf-backdrop {
  position: fixed;
  inset: 0;
  background: var(--vp-backdrop-bg-color, rgba(0, 0, 0, 0.55));
  backdrop-filter: blur(2px);
}

.pf-shell {
  position: relative;
  z-index: 1;
  display: flex;
  flex-direction: column;
  width: min(100%, 640px);
  max-height: min(78vh, 680px);
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  background: var(--vp-c-bg);
  box-shadow: 0 20px 50px rgba(0, 0, 0, 0.35);
  overflow: hidden;
}

@media (max-width: 767px) {
  .PagefindSearchBox {
    padding: 0;
  }

  .pf-shell {
    width: 100%;
    height: 100dvh;
    max-height: 100dvh;
    border: 0;
    border-radius: 0;
  }
}

.pf-search-bar {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px 14px;
  border-bottom: 1px solid var(--vp-c-divider);
  background: var(--vp-c-bg);
}

.pf-bar-icon {
  display: flex;
  align-items: center;
  color: var(--vp-c-brand-1);
  flex-shrink: 0;
}

.pf-bar-icon svg {
  width: 18px;
  height: 18px;
}

.pf-sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
  border: 0;
}

.pf-input {
  flex: 1;
  min-width: 0;
  border: 0;
  background: transparent;
  color: var(--vp-c-text-1);
  font-size: 16px;
  line-height: 1.4;
  outline: none;
}

.pf-input::placeholder {
  color: var(--vp-c-text-3);
}

.pf-input::-webkit-search-cancel-button {
  display: none;
}

.pf-icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 4px 6px;
  border: 1px solid transparent;
  border-radius: 6px;
  background: transparent;
  color: var(--vp-c-text-2);
  cursor: pointer;
}

.pf-icon-btn:hover {
  color: var(--vp-c-text-1);
  background: var(--vp-c-bg-soft);
}

.pf-icon-btn:focus-visible {
  outline: 2px solid var(--vp-c-brand-1);
  outline-offset: 1px;
}

.pf-icon-btn svg {
  width: 16px;
  height: 16px;
}

.pf-close-btn {
  border-color: var(--vp-c-divider);
  font-size: 11px;
  font-weight: 600;
  line-height: 1;
  padding: 5px 7px;
}

.pf-filters {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  padding: 8px 14px;
  border-bottom: 1px solid var(--vp-c-divider);
  background: var(--vp-c-bg-soft);
}

.pf-filter-pill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 4px 10px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 999px;
  background: var(--vp-c-bg);
  color: var(--vp-c-text-2);
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: border-color 0.15s, color 0.15s, background-color 0.15s;
}

.pf-filter-pill:hover {
  border-color: var(--vp-c-brand-1);
  color: var(--vp-c-text-1);
}

.pf-filter-pill.active {
  border-color: var(--vp-c-brand-1);
  background: var(--vp-c-brand-soft);
  color: var(--vp-c-brand-1);
}

.pf-filter-pill:focus-visible {
  outline: 2px solid var(--vp-c-brand-1);
  outline-offset: 1px;
}

.pf-filter-count {
  font-size: 11px;
}

@media (max-width: 480px) {
  .pf-filters {
    gap: 2px;
    padding: 6px;
  }

  .pf-filter-pill {
    flex: 1 0 auto;
    flex-direction: column;
    justify-content: center;
    gap: 0;
    padding: 4px;
    border-radius: 8px;
    line-height: 16px;
  }
}

.pf-body {
  flex: 1;
  overflow-y: auto;
  padding: 12px 14px;
  background: var(--vp-c-bg-soft);
}

.pf-status,
.pf-more,
.pf-empty {
  padding: 24px 12px;
  text-align: center;
  color: var(--vp-c-text-2);
  font-size: 14px;
}

.pf-empty-title {
  margin: 0 0 12px;
  overflow-wrap: anywhere;
}

.pf-suggestions {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 8px;
}

.pf-suggestion {
  padding: 5px 10px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 6px;
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 13px;
  font-family: var(--vp-font-family-mono);
  cursor: pointer;
}

.pf-suggestion:hover {
  border-color: var(--vp-c-brand-1);
  color: var(--vp-c-brand-1);
}

.pf-suggestion:focus-visible,
.pf-group-title:focus-visible {
  outline: 2px solid var(--vp-c-brand-1);
  outline-offset: 2px;
}

.pf-groups {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.pf-group {
  border: 1px solid var(--vp-c-divider);
  border-radius: 10px;
  background: var(--vp-c-bg);
  overflow: hidden;
}

.pf-group-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 9px 12px;
  border-bottom: 1px solid var(--vp-c-divider);
  background: var(--vp-c-bg-elv, var(--vp-c-bg));
}

.pf-group-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--vp-c-text-1);
  text-decoration: none;
  min-width: 0;
  overflow-wrap: anywhere;
}

.pf-group-title:hover {
  color: var(--vp-c-brand-1);
}

.pf-section-badge {
  flex-shrink: 0;
  padding: 2px 7px;
  border-radius: 999px;
  background: var(--vp-c-bg-soft);
  border: 1px solid var(--vp-c-divider);
  color: var(--vp-c-text-2);
  font-size: 11px;
  font-weight: 500;
}

.pf-group-items {
  margin: 0;
  padding: 6px;
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.pf-item {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 8px 10px;
  border: 1px solid transparent;
  border-radius: 7px;
  color: var(--vp-c-text-1);
  text-decoration: none;
  transition: background-color 0.12s, border-color 0.12s;
}

.pf-item.selected,
.pf-item:hover {
  border-color: var(--vp-c-brand-1);
  background: var(--vp-c-brand-soft);
}

.pf-item:focus-visible {
  outline: 2px solid var(--vp-c-brand-1);
  outline-offset: -2px;
}

.pf-item-heading {
  font-size: 13px;
  font-weight: 600;
  color: var(--vp-c-text-1);
}

.pf-hash {
  color: var(--vp-c-brand-1);
  margin-right: 4px;
}

.pf-excerpt {
  font-size: 13px;
  line-height: 1.5;
  color: var(--vp-c-text-1);
  overflow-wrap: anywhere;
}

.pf-excerpt mark {
  padding: 0 2px;
  border-radius: 3px;
  background: var(--vp-c-brand-soft);
  color: inherit;
  font-weight: 600;
}

.pf-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 14px;
  border-top: 1px solid var(--vp-c-divider);
  background: var(--vp-c-bg);
  font-size: 12px;
  color: var(--vp-c-text-2);
}

.pf-hints {
  display: none;
  align-items: center;
  gap: 14px;
  margin: 0;
  padding: 0;
  list-style: none;
}

@media (min-width: 640px) {
  .pf-hints {
    display: flex;
  }
}

.pf-hints kbd {
  display: inline-block;
  margin-right: 4px;
  padding: 1px 5px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 4px;
  background: var(--vp-c-bg-soft);
  font-family: var(--vp-font-family-base);
  font-size: 11px;
  color: var(--vp-c-text-1);
}

.pf-total {
  margin-left: auto;
  font-size: 12px;
}
</style>

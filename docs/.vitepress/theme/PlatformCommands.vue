<script setup lang="ts">
import { useId } from 'vue';

const platform = defineModel<'linux' | 'windows'>({ required: true });
const id = useId();
</script>

<template>
  <div class="platform-commands" role="group" aria-label="Command platform">
    <input :id="`${id}-linux`" v-model="platform" :name="id" type="radio" value="linux">
    <label :for="`${id}-linux`">Linux</label>
    <input :id="`${id}-windows`" v-model="platform" :name="id" type="radio" value="windows">
    <label :for="`${id}-windows`">Windows</label>
    <div class="linux"><slot name="linux" /></div>
    <div class="windows"><slot name="windows" /></div>
  </div>
</template>

<style scoped>
.platform-commands {
  position: relative;
  margin: 16px 0;
  padding: 0 12px;
  border-radius: 8px;
  background: var(--vp-code-tab-bg);
}

input {
  position: absolute;
  opacity: 0;
}

label {
  display: inline-block;
  padding: 0 12px;
  border-bottom: 2px solid transparent;
  cursor: pointer;
  font-size: 14px;
  line-height: 44px;
  color: var(--vp-code-tab-text-color);
}

input:checked + label {
  border-color: var(--vp-code-tab-active-bar-color);
  color: var(--vp-code-tab-active-text-color);
}

input:focus-visible + label {
  outline: 2px solid var(--vp-c-brand-1);
  outline-offset: -2px;
}

input[value="linux"]:checked ~ .windows,
input[value="windows"]:checked ~ .linux {
  display: none;
}

.platform-commands :deep(div[class*="language-"]) {
  position: static;
  margin: 0 -12px;
  border-top: 1px solid var(--vp-code-tab-divider);
  border-radius: 0 0 8px 8px;
}

.platform-commands :deep(button.copy) {
  top: 3px;
  opacity: 1;
}

.platform-commands :deep(span.lang) {
  top: 10px;
  right: 64px;
  color: var(--vp-c-text-2);
}

.platform-commands :deep(button.copied + span.lang) {
  visibility: hidden;
}

.platform-commands :deep(pre code) {
  white-space: normal;
}

/* Indent wrapped flags so they don't look like a separate command. */
.platform-commands :deep(code .line) {
  display: block;
  padding-left: 2ch;
  text-indent: -2ch;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

@media (max-width: 639px) {
  .platform-commands {
    margin-inline: -24px;
    border-radius: 0;
  }
}
</style>

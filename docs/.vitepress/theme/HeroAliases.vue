<template>
  <a class="aliases" href="https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/aliases"
    aria-label="View the full Git aliases file on GitHub">
    <span class="filename">symlinks/config/git/aliases <span aria-hidden="true">↗</span></span>
    <pre><code><span class="section">[alias]</span>
  <span>br</span>  = branch
  <span>di</span>  = diff
  <span>dis</span> = diff --staged
  <span>st</span>  = status --short --branch</code></pre>
  </a>
</template>

<style scoped>
.aliases {
  display: block;
  border: 1px solid #383b53;
  border-radius: 12px;
  background: #1a1b26;
  box-shadow: 0 14px 65px #426ab82b;
  font-family: var(--vp-font-family-mono);
  text-align: left;
  color: #c0caf5;
}

.aliases:hover,
.aliases:focus-visible {
  border-color: #7aa2f7;
}

.filename {
  display: flex;
  justify-content: space-between;
  border-bottom: 1px solid #383b53;
  border-radius: 11px 11px 0 0;
  padding: 8px 16px;
  background: #202231;
  font-size: 13px;
  line-height: 20px;
  color: #a9b1d6;
}

.filename span {
  font-size: 18px;
  color: #7aa2f7;
}

pre {
  margin: 0;
  padding: 12px 16px;
  white-space: pre-wrap;
  font-size: 14px;
  line-height: 1.5;
}

code span {
  color: #7dcfff;
}

code .section {
  color: #bb9af7;
}

@media (min-width: 640px) {
  pre {
    padding: 16px 20px 20px;
    font-size: 15px;
    line-height: 1.7;
  }
}
</style>

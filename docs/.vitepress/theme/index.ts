import DefaultTheme from 'vitepress/theme';
import { useData, type Theme } from 'vitepress';
import { defineComponent, h } from 'vue';
import HeroAliases from './HeroAliases.vue';
import MermaidDiagram from './MermaidDiagram.vue';
import PagefindSearch from './PagefindSearch.vue';
import './style.css';

const renderSiteFooter = (className: string) => h('div', { class: className }, [
  'Created by ',
  h('a', { href: 'https://stuartneivandt.com/' }, 'Stuart Neivandt'),
  '.',
]);

export default {
  extends: DefaultTheme,
  Layout: defineComponent({
    setup() {
      const { frontmatter } = useData();
      return () => h(DefaultTheme.Layout, null, {
        'nav-bar-content-before': () => h(PagefindSearch),
        'home-hero-image': () => h(HeroAliases),
        'doc-after': () => renderSiteFooter('site-footer'),
        'layout-bottom': () => (frontmatter.value.layout === 'home' ? renderSiteFooter('site-footer site-footer--home') : null),
      });
    },
  }),
  enhanceApp({ app }) {
    app.component('MermaidDiagram', MermaidDiagram);
  },
} satisfies Theme;

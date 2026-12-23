import { expect, test, type Page } from '@playwright/test';
import {
  assertNoPageOverflow,
  documentRoutes,
  documents,
  guideRoutes,
  openSearch,
  toggleTheme,
} from './helpers';

async function assertDiagramReadable(page: Page) {
  const diagram = page.locator('.mermaid svg');
  // Mermaid loads asynchronously; shared runners can delay a cold render.
  await expect(diagram).toBeVisible({ timeout: 30_000 });
  await expect(diagram.locator('title')).not.toBeEmpty();
  await expect(diagram.locator('desc')).not.toBeEmpty();
  await expect(diagram).toHaveAttribute('aria-labelledby', /.+/);
  const labels = await diagram.evaluate((svg) => {
    const viewBox = svg.getAttribute('viewBox')?.split(/\s+/).map(Number);
    if (!viewBox) throw new Error('Diagram has no viewBox');
    const scale = svg.getBoundingClientRect().width / viewBox[2];
    return [...svg.querySelectorAll('.nodeLabel')].map((label) => parseFloat(getComputedStyle(label).fontSize) * scale);
  });
  expect(labels.length).toBeGreaterThan(0);
  for (const size of labels) expect(size).toBeGreaterThanOrEqual(14);
  const frame = page.locator('.mermaid');
  expect(await frame.evaluate((element) => element.scrollWidth - element.clientWidth)).toBeLessThanOrEqual(1);
  await assertNoPageOverflow(page);
  return await diagram.getAttribute('id');
}

for (const theme of ['light', 'dark'] as const) {
  test(`header, search, and outline stay stable during startup in ${theme} mode`, async ({ page, isMobile }) => {
    await page.addInitScript((choice) => localStorage.setItem('vitepress-theme-appearance', choice), theme);
    let start!: () => void;
    const scripts = new Promise<void>((resolve) => { start = resolve; });
    await page.route(/\.js(?:\?|$)/, async (route) => {
      await scripts;
      await route.continue();
    });
    const errors: string[] = [];
    page.on('console', (message) => {
      if (/hydration/i.test(message.text())) errors.push(message.text());
    });
    const appearance = () => page.evaluate(() => {
      const selectors = ['.VPNavBar', '.VPNavBar .title', '#doc-search button', '.VPDocAsideOutline'];
      return selectors.map((selector) => {
        const element = document.querySelector(selector)!;
        const rect = element.getBoundingClientRect();
        const style = getComputedStyle(element);
        return { x: rect.x, y: rect.y, width: rect.width, height: rect.height,
          background: style.backgroundColor, color: style.color };
      });
    });
    try {
      await page.goto('/quickstart', { waitUntil: 'commit' });
      await expect(page.locator('.VPNavBar')).toHaveClass(/has-sidebar/);
      await expect(page.locator('#doc-search button')).toBeVisible();
      await page.evaluate(async () => { await document.fonts.ready; });
      const outline = page.locator('.VPDocAsideOutline .outline-link');
      const headings = await outline.allTextContents();
      expect(headings.length).toBeGreaterThan(0);
      if (!isMobile) {
        await expect(outline.first()).toBeVisible();
        expect(await outline.evaluateAll((links) =>
          links.filter((link) => link.scrollWidth > link.clientWidth).map((link) => link.textContent),
        )).toEqual([]);
      }
      const before = await appearance();
      start();
      await page.waitForLoadState('networkidle');
      expect(await appearance()).toEqual(before);
      await expect(outline).toHaveText(headings);
      expect(errors).toEqual([]);
      await openSearch(page);
      await expect(page.locator('.PagefindSearchBox')).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(page.locator('.PagefindSearchBox')).toHaveCount(0);
      await expect(page.getByRole('button', { name: 'Search', exact: true })).toBeFocused();
    } finally {
      start();
      await page.unrouteAll({ behavior: 'wait' });
    }
  });
}

test('the hero landing page and grouped Guides navigation work cleanly', async ({ page, isMobile }) => {
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  await page.goto('/');
  await expect(page).toHaveTitle('Dotfiles by Stuart Neivandt | Arch Linux & Windows');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Dotfiles');
  const heroImage = page.locator('.VPHome .VPHero .image-src');
  await expect(heroImage).toHaveAttribute('src', '/assets/logo-hero.png');
  await expect(heroImage).toHaveAttribute('alt', 'Dotfiles by Stuart Neivandt logo');
  await expect(heroImage).toBeInViewport({ ratio: 1 });
  expect(await heroImage.evaluate((element: HTMLImageElement) => {
    const style = getComputedStyle(element);
    return {
      complete: element.complete,
      width: element.naturalWidth,
      height: element.naturalHeight,
      borderStyle: style.borderStyle,
      boxShadow: style.boxShadow,
    };
  })).toEqual({ complete: true, width: 512, height: 512, borderStyle: 'none', boxShadow: 'none' });
  const heroWordmark = await page.locator('.VPHome .VPHero .heading .name.clip').evaluate((element) => {
    const style = getComputedStyle(element);
    const rect = element.getBoundingClientRect();
    return {
      mask: style.maskImage !== 'none' ? style.maskImage : style.webkitMaskImage,
      width: rect.width,
      height: rect.height,
    };
  });
  expect(heroWordmark.mask).toMatch(/url\(/);
  expect(heroWordmark.width).toBeGreaterThan(0);
  expect(heroWordmark.height).toBeGreaterThan(0);
  expect(heroWordmark.width / heroWordmark.height).toBeCloseTo(193.7 / 42.9, 1);
  await expect(page.locator('meta[name="author"]')).toHaveAttribute('content', 'Stuart Neivandt');
  await expect(page.locator('meta[name="theme-color"]')).toHaveAttribute('content', '#1a1b26');
  await expect(page.locator('meta[name="robots"]')).toHaveAttribute('content', 'index, follow, max-image-preview:large');
  await expect(page.locator('link[rel="canonical"]')).toHaveAttribute('href', 'https://dotfiles.stuartneivandt.com/');
  await expect(page.locator('meta[property="og:type"]')).toHaveAttribute('content', 'website');
  await expect(page.locator('meta[property="og:site_name"]')).toHaveAttribute('content', 'Dotfiles');
  await expect(page.locator('meta[property="og:locale"]')).toHaveAttribute('content', 'en_US');
  await expect(page.locator('meta[property="og:url"]')).toHaveAttribute('content', 'https://dotfiles.stuartneivandt.com/');
  await expect(page.locator('meta[property="og:image"]')).toHaveAttribute('content', 'https://dotfiles.stuartneivandt.com/assets/og-image.png');
  await expect(page.locator('meta[name="twitter:card"]')).toHaveAttribute('content', 'summary_large_image');
  await expect(page.locator('meta[name="twitter:image"]')).toHaveAttribute('content', 'https://dotfiles.stuartneivandt.com/assets/og-image.png');
  await expect(page.locator('.VPFeatures .VPFeature')).toHaveCount(0);
  const homeAbout = page.locator('.home-about');
  await expect(homeAbout.locator('p').first()).not.toBeEmpty();
  await expect(homeAbout.locator('p a')).toHaveCount(0);
  const homeExplore = page.locator('.home-explore');
  await expect(homeExplore.locator('a[href="/arch-desktop"]')).toBeVisible();
  await expect(homeExplore.locator('a[href="/package-management"]')).toBeVisible();
  const topicNames = ['Platforms and packages', 'Terminal and Git', 'Editors and AI'];
  await expect(homeExplore.locator('h3')).toHaveText(topicNames);
  const topicLinks = await homeExplore.locator('ul').evaluateAll(lists =>
    lists.map(list => Array.from(list.querySelectorAll('a'), link => link.pathname)));
  await expect(page.locator('img[src="/assets/terminal-screenshot.svg"]')).toHaveCount(0);
  const [heroBox, aboutBox, exploreBox, footerBox] = await Promise.all([
    page.locator('.VPHome .VPHero .container').boundingBox(),
    homeAbout.boundingBox(),
    homeExplore.boundingBox(),
    page.locator('.site-footer--home').boundingBox(),
  ]);
  expect(aboutBox!.y + aboutBox!.height).toBeLessThanOrEqual(exploreBox!.y);
  expect(Math.abs(heroBox!.x - aboutBox!.x)).toBeLessThanOrEqual(1);
  expect(Math.abs(heroBox!.width - aboutBox!.width)).toBeLessThanOrEqual(1);
  expect(Math.abs(heroBox!.x - exploreBox!.x)).toBeLessThanOrEqual(1);
  expect(Math.abs(heroBox!.width - exploreBox!.width)).toBeLessThanOrEqual(1);
  expect(Math.abs(heroBox!.x - footerBox!.x)).toBeLessThanOrEqual(1);
  expect(Math.abs(heroBox!.width - footerBox!.width)).toBeLessThanOrEqual(1);
  const footer = page.locator('.site-footer');
  const footerLink = footer.getByRole('link', { name: 'Stuart Neivandt', exact: true });
  await expect(footerLink).toBeVisible();
  await expect(footerLink).toHaveAttribute('href', 'https://stuartneivandt.com/');
  expect(JSON.parse(await page.locator('head script[type="application/ld+json"]').textContent() ?? '')).toMatchObject({
    '@context': 'https://schema.org',
    '@graph': [
      { '@type': 'WebSite', name: 'Dotfiles', url: 'https://dotfiles.stuartneivandt.com/', image: { '@id': 'https://dotfiles.stuartneivandt.com/#logo-image' }, creator: { '@id': 'https://stuartneivandt.com/#person' } },
      { '@type': 'WebPage', name: 'Dotfiles by Stuart Neivandt | Arch Linux & Windows', url: 'https://dotfiles.stuartneivandt.com/', primaryImageOfPage: { '@id': 'https://dotfiles.stuartneivandt.com/#logo-image' } },
      { '@type': 'ImageObject', '@id': 'https://dotfiles.stuartneivandt.com/#logo-image', url: 'https://dotfiles.stuartneivandt.com/assets/logo-hero.png', width: 512, height: 512 },
      { '@type': 'SoftwareSourceCode', name: 'Dotfiles', codeRepository: 'https://github.com/sneivandt/dotfiles', programmingLanguage: 'Rust', image: { '@id': 'https://dotfiles.stuartneivandt.com/#logo-image' } },
      { '@type': 'Person', '@id': 'https://stuartneivandt.com/#person', name: 'Stuart Neivandt', alternateName: 'sneivandt', url: 'https://stuartneivandt.com/' },
    ],
  });
  await expect(page.locator('link[rel="icon"][type="image/svg+xml"]')).toHaveAttribute('href', '/favicon.svg');
  await expect(page.locator('link[rel="icon"][type="image/png"]')).toHaveAttribute('href', '/favicon.png');
  await expect(page.locator('link[rel="alternate icon"]')).toHaveAttribute('href', '/favicon.ico');
  await expect(page.locator('link[rel="apple-touch-icon"]')).toHaveAttribute('href', '/apple-touch-icon.png');
  await expect(page.locator('.VPNavBarTitle a')).toHaveAccessibleName('Dotfiles');
  await expect(page.locator('.VPNavBarTitle img.logo')).toBeVisible();
  const hero = page.locator('.VPHero');
  await expect(hero.getByRole('link', { name: 'Commands' })).toHaveAttribute('href', '/everyday-commands');
  await expect(hero.getByRole('link', { name: 'Tasks' })).toHaveAttribute('href', '/task-reference');
  const setup = hero.getByRole('link', { name: 'Quickstart', exact: true });
  await expect(setup).toBeInViewport();
  await expect(setup).toHaveAttribute('href', '/quickstart');
  const actionTops = await page.locator('.VPHero .actions .VPButton').evaluateAll(
    (buttons) => buttons.map((button) => Math.round(button.getBoundingClientRect().top)),
  );
  expect(actionTops).toHaveLength(3);
  expect(new Set(actionTops).size).toBe(1);
  if (!isMobile) await expect(page.locator('.VPNavBarMenu a.active')).toHaveCount(0);
  await assertNoPageOverflow(page);

  await setup.click();
  await expect(page).toHaveURL('/quickstart');
  await expect(page).toHaveTitle('Quickstart | Dotfiles');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Quickstart');
  await expect(footerLink).toBeVisible();
  await expect(footerLink).toHaveAttribute('href', 'https://stuartneivandt.com/');
  if (isMobile) await page.getByRole('button', { name: 'Menu', exact: true }).click();
  const sidebar = page.locator('.VPSidebar');
  const groups = sidebar.locator('.group');
  await expect(groups.getByRole('heading')).toHaveText([
    'Start here', 'Customize your setup', ...topicNames, 'Troubleshoot and recover',
  ]);
  await expect(groups.nth(0).getByRole('link')).toHaveText(['Quickstart', 'Security and trust', 'Everyday commands']);
  await expect(groups.nth(1).getByRole('link')).toHaveText(['Profiles and categories', 'Manage home links', 'Private overlays']);
  expect(topicLinks).toHaveLength(topicNames.length);
  for (const [index, paths] of topicLinks.entries()) {
    const links = groups.nth(index + 2).locator('a');
    expect(await links.evaluateAll(items => items.map(item => item.getAttribute('href')))).toEqual(paths);
  }
  await expect(groups.last().getByRole('link')).toHaveText([
    'Troubleshooting', 'Startup problems', 'Remove or move dotfiles',
  ]);
  await expect(sidebar.locator('.group a').first()).toBeVisible();
  if (isMobile) {
    await page.keyboard.press('Escape');
    await expect(sidebar).not.toHaveClass(/open/);
  } else {
    await expect(page.locator('.VPNavBarMenu a.active')).toHaveText('Guides');
  }
  await page.locator('.VPNavBarTitle a').click();
  await expect(page).toHaveURL('/');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Dotfiles');
  await assertNoPageOverflow(page);
});

test('setup platform tabs switch together without hiding safety guidance', async ({ page, isMobile }) => {
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  await page.goto('/quickstart', { waitUntil: 'networkidle' });
  const groups = page.getByRole('group', { name: 'Command platform' });
  const commands = groups.locator('pre:visible');
  const count = await groups.count();
  expect(count).toBeGreaterThan(1);
  await expect(groups.locator('.linux pre:visible')).toHaveCount(count);
  await groups.first().getByText('Windows', { exact: true }).click();
  await expect(groups.locator('.windows pre:visible')).toHaveCount(count);
  await expect(groups.locator('.linux pre:visible')).toHaveCount(0);
  await expect(page.locator('.custom-block.warning').first()).toBeVisible();
  expect(await commands.evaluateAll((blocks) => blocks.every((block) => block.scrollWidth <= block.clientWidth))).toBe(true);
  await groups.last().getByRole('radio', { name: 'Windows' }).press('ArrowLeft');
  await expect(groups.locator('.linux pre:visible')).toHaveCount(count);
  await expect(groups.getByRole('radio', { name: 'Linux', checked: true })).toHaveCount(count);
  await assertNoPageOverflow(page);
});

test('platform tabs remember the last choice across pages and reloads', async ({ page, isMobile }) => {
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  const groups = page.getByRole('group', { name: 'Command platform' });
  await page.goto('/quickstart', { waitUntil: 'networkidle' });
  await groups.first().getByText('Windows', { exact: true }).click();
  await page.getByRole('link', { name: 'move the checkout or remove dotfiles' }).click();
  await expect(page).toHaveURL('/remove-or-move-dotfiles');
  await expect(groups.first().locator('.windows pre')).toBeVisible();
  await assertNoPageOverflow(page);

  await page.goto('/contributing');
  await expect(groups.first().locator('.windows pre')).toBeVisible();
  await page.reload();
  await expect(groups.last().locator('.windows pre')).toBeVisible();
  await groups.last().getByRole('radio', { name: 'Windows' }).press('ArrowLeft');
  await expect(groups.first().locator('.linux pre')).toBeVisible();
  await page.goto('/launcher', { waitUntil: 'networkidle' });
  await expect(groups.first().locator('.linux pre')).toBeVisible();
});

test('platform tabs still switch during navigation when storage is blocked', async ({ page }) => {
  await page.addInitScript(() => {
    const { getItem, setItem } = Storage.prototype;
    Storage.prototype.getItem = function (key) {
      if (key === 'dotfiles-command-platform') throw new DOMException('Blocked', 'SecurityError');
      return getItem.call(this, key);
    };
    Storage.prototype.setItem = function (key, value) {
      if (key === 'dotfiles-command-platform') throw new DOMException('Blocked', 'SecurityError');
      setItem.call(this, key, value);
    };
  });
  await page.goto('/launcher', { waitUntil: 'networkidle' });
  const group = page.getByRole('group', { name: 'Command platform' });
  await group.getByText('Windows', { exact: true }).click();
  await page.locator('main a[href$="/path"]').first().click();
  await expect(page).toHaveURL('/path');
  await expect(group.first().locator('.windows pre')).toBeVisible();
});

test('header navigation and direct links select the matching sidebar', async ({ page, isMobile }) => {
  await page.goto('/quickstart');
  await expect(page).toHaveTitle('Quickstart | Dotfiles');
  await expect(page.locator('meta[name="robots"]')).toHaveAttribute('content', 'noindex, follow');
  await expect(page.locator('link[rel="canonical"]')).toHaveAttribute('href', 'https://dotfiles.stuartneivandt.com/quickstart');
  await expect(page.locator('meta[property="og:type"]')).toHaveAttribute('content', 'article');
  await expect(page.locator('meta[property="og:site_name"]')).toHaveAttribute('content', 'Dotfiles');
  await expect(page.locator('meta[property="og:url"]')).toHaveAttribute('content', 'https://dotfiles.stuartneivandt.com/quickstart');
  await expect(page.locator('meta[property="og:image"]')).toHaveAttribute('content', 'https://dotfiles.stuartneivandt.com/assets/og-image.png');
  await expect(page.locator('meta[name="twitter:card"]')).toHaveAttribute('content', 'summary_large_image');
  await expect(page.locator('.site-footer').getByRole('link', { name: 'Stuart Neivandt', exact: true })).toHaveAttribute('href', 'https://stuartneivandt.com/');
  for (const [label, entry] of [
    ['Tasks', '/task-reference'],
    ['CLI reference', '/cli-reference'],
    ['Development', '/contributing'],
    ['Guides', '/quickstart'],
  ] as const) {
    if (isMobile) await page.getByRole('button', { name: 'mobile navigation', exact: true }).click();
    await page.locator(isMobile ? '.VPNavScreen' : '.VPNavBarMenu').getByRole('link', { name: label, exact: true }).click();
    await expect(page).toHaveURL(entry);
    await expect(page.locator(`.VPSidebar a[href="${entry}"]`)).toHaveCount(1);
    if (label === 'CLI reference') {
      const groups = page.locator('.VPSidebar .group');
      await expect(groups.locator('h2')).toHaveText(['Running the CLI', 'Inspecting results']);
      await expect(groups.nth(0).locator('a')).toHaveText(['Commands and flags', 'Configuration', 'Wrapper and self-update']);
      await expect(groups.nth(1).locator('a')).toHaveText(['Path lookup', 'Run logs', 'Output and exit codes']);
    }
    if (!isMobile) await expect(page.locator('.VPNavBarMenu a.active')).toHaveText(label);
  }
  await page.goto('/path-lookup');
  await expect(page.locator('.VPSidebar a[href="/cli-reference"]')).toHaveCount(1);
  await page.goto('/path');
  await expect(page.locator('.VPSidebar a[href="/task-reference"]')).toHaveCount(1);
});

test('task groups collapse separately from the task catalog', async ({ page, isMobile }) => {
  await page.goto('/symlinks');
  if (isMobile) await page.getByRole('button', { name: 'Menu', exact: true }).click();
  const sidebar = page.locator('.VPSidebar');
  const overviewGroup = sidebar.locator('.group')
    .filter({ has: page.getByRole('link', { name: 'Task catalog', exact: true }) });
  const filesGroup = sidebar.locator('.group')
    .filter({ has: page.getByRole('heading', { name: 'Files and Git', exact: true }) });
  const validationTasks = sidebar.locator('.group')
    .filter({ has: page.getByRole('heading', { name: 'Validation', exact: true }) });
  await expect(overviewGroup.getByRole('link')).toHaveText(['Task catalog']);
  await expect(sidebar.locator('a[href="/cli-reference"]')).toHaveCount(0);
  const toggle = filesGroup.getByRole('button', { name: 'toggle section', exact: true });
  await toggle.click();
  await expect(page).toHaveURL('/symlinks');
  await expect(filesGroup.getByRole('link', { name: 'Symlinks', exact: true })).not.toBeVisible();
  await expect(validationTasks.getByRole('link', { name: 'Config diagnostics', exact: true })).toBeVisible();
  await expect(sidebar.getByRole('link', { name: 'Quickstart', exact: true })).toHaveCount(0);
  await expect(sidebar.getByRole('link', { name: 'Task catalog', exact: true })).toBeVisible();
  await sidebar.getByRole('link', { name: 'Task catalog', exact: true }).click();
  await expect(page).toHaveURL('/task-reference');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Task catalog');
  if (isMobile) await page.getByRole('button', { name: 'Menu', exact: true }).click();
  await expect(filesGroup.getByRole('link', { name: 'Symlinks', exact: true })).not.toBeVisible();
  await toggle.click();
  await expect(filesGroup.getByRole('link', { name: 'Symlinks', exact: true })).toBeVisible();
  const last = validationTasks.getByRole('link', { name: 'APM plugins', exact: true });
  await last.scrollIntoViewIfNeeded();
  await expect(last).toBeInViewport();
  await last.click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('APM plugins');
  await assertNoPageOverflow(page);
});

test('searching from CLI reference switches the sidebar to Guides', async ({ page, isMobile }) => {
  await page.goto('/cli-reference');
  await openSearch(page);
  await page.locator('#pagefind-search-input').fill('"Add a home link"');
  const result = page.locator('.PagefindSearchBox a[href*="/manage-home-links#add-a-home-link"]').first();
  await expect(result).toBeVisible({ timeout: 30_000 });
  await result.click();
  await expect(page).toHaveURL('/manage-home-links#add-a-home-link');
  await expect(page.locator('.VPSidebar').getByRole('link', { name: 'Profiles and categories', exact: true })).toHaveCount(1);
  await expect(page.locator('.VPSidebar a[href="/cli-reference"]')).toHaveCount(0);
  if (!isMobile) await expect(page.locator('.VPNavBarMenu a.active')).toHaveText('Guides');
  await assertNoPageOverflow(page);
});

test('Tasks and CLI reference filter the same search into distinct destinations', async ({ page, isMobile }) => {
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  await page.goto('/cli-reference');
  await openSearch(page);
  await page.locator('#pagefind-search-input').fill('symlinks');
  const filters = page.locator('.pf-filter-pill');
  const tasks = filters.filter({ hasText: 'Tasks' });
  await expect(tasks).toHaveText(/Tasks\s*\d+/);
  await filters.filter({ hasText: 'CLI reference' }).click();
  const badges = page.locator('.pf-section-badge');
  await expect(badges.first()).toHaveText('CLI reference');
  await expect(page.locator('.pf-group-title[href="/symlinks"]')).toHaveCount(0);
  await tasks.click();
  await expect(badges.first()).toHaveText('Tasks');
  await page.locator('.pf-group-title[href="/symlinks"]').click();
  await expect(page).toHaveURL('/symlinks');
  await expect(page.locator('.VPSidebar a[href="/task-reference"]')).toHaveCount(1);
  if (!isMobile) await expect(page.locator('.VPNavBarMenu a.active')).toHaveText('Tasks');
});

test('search reaches later matches and Enter opens the focused page title', async ({ page, isMobile }) => {
  if (isMobile) await page.setViewportSize({ width: 375, height: 812 });
  await page.goto('/');
  await openSearch(page);
  await page.locator('#pagefind-search-input').fill('dot');
  const more = page.getByRole('button', { name: 'Show more results' });
  await expect(more).toBeVisible();
  const titles = page.locator('.pf-group-title');
  const count = await titles.count();
  await expect(page.locator('.pf-filter-pill', { hasText: 'Guides' })).toHaveText(/Guides\s*\d+/);
  await more.press('Enter');
  const next = titles.nth(count);
  await expect(next).toBeFocused();
  await expect(next).toBeInViewport();
  const destination = await next.evaluate((link: HTMLAnchorElement) => link.href);
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(destination);
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('operator searches open the relevant page or option section from the keyboard', async ({ page, isMobile }) => {
  if (isMobile) await page.setViewportSize({ width: 375, height: 812 });
  await page.goto('/');
  for (const [query, destination] of [
    ['how do I uninstall dotfiles?', '/remove-or-move-dotfiles'],
    ['where are my logs?', '/run-logs'],
    ['dot why', '/path-lookup'],
    ['--only', '/cli-reference#task-selection-and-previews'],
    ['--mode', '/run-logs#log-filters'],
  ]) {
    await openSearch(page);
    const input = page.locator('#pagefind-search-input');
    await input.fill(query);
    await expect(page.locator('.pf-item.selected'), query).toBeVisible();
    await input.press('Enter');
    const [path, section] = destination.split('#');
    await expect(page, query).toHaveURL((url) => url.pathname === path && (!section || url.hash === `#${section}`));
    await expect(page.locator(section ? `main #${section}` : 'main h1')).toBeInViewport();
  }
});

test('sidebar groups start expanded and collapse with their right-hand arrow', async ({ page, isMobile }) => {
  await page.goto('/quickstart');
  if (isMobile) await page.getByRole('button', { name: 'Menu', exact: true }).click();
  const group = page.locator('.VPSidebar .group').filter({ has: page.getByRole('heading', { name: 'Start here', exact: true }) });
  const link = group.getByRole('link', { name: 'Quickstart', exact: true });
  await expect(link).toBeVisible();
  const control = group.getByRole('button', { name: 'toggle section', exact: true });
  await expect(control).toBeVisible();
  await control.click();
  await expect(link).not.toBeVisible();
  await control.click();
  await expect(link).toBeVisible();
});

for (const theme of ['light', 'dark'] as const) {
  test(`navigation scrolls to the last guide in ${theme} mode`, async ({ page, isMobile }) => {
    await page.addInitScript((choice) => localStorage.setItem('vitepress-theme-appearance', choice), theme);
    await page.setViewportSize({ width: isMobile ? 375 : 1440, height: 600 });
    await page.goto('/quickstart');
    if (isMobile) await page.getByRole('button', { name: 'Menu', exact: true }).click();
    const sidebar = page.locator('.VPSidebar');
    await expect(sidebar).toBeVisible();
    const dimensions = await sidebar.evaluate((element) => ({
      contentHeight: element.scrollHeight,
      visibleHeight: element.clientHeight,
    }));
    expect(dimensions.contentHeight).toBeGreaterThan(dimensions.visibleHeight);
    await sidebar.evaluate((element) => { element.scrollTop = element.scrollHeight; });
    expect(await sidebar.evaluate((element) => element.scrollTop)).toBeGreaterThan(0);
    const lastGuide = sidebar.getByRole('link').last();
    await expect(lastGuide).toBeInViewport();
    await lastGuide.click();
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('Remove or move dotfiles');
    await assertNoPageOverflow(page);
  });
}

test('task catalog labels open dedicated pages without horizontal overflow', async ({ page, isMobile }) => {
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  await page.goto('/task-reference');
  const catalog = page.locator('main table').filter({ hasText: 'agent-settings' });
  const detail = catalog.getByRole('link', { name: 'APM packages', exact: true });
  await expect(detail).toHaveAttribute('href', /^(?:\.\/|\/)apm-packages$/);
  if (isMobile) {
    const dimensions = await catalog.evaluate((element) => ({
      content: element.scrollWidth,
      visible: element.clientWidth,
    }));
    expect(dimensions.visible).toBeLessThanOrEqual(375);
  }
  await detail.click();
  await expect(page).toHaveURL(/\/apm-packages$/);
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('APM packages');
});

const narrowWidthShardCount = 4;
const sortedDocumentRoutes = [...documentRoutes].sort();
for (let shard = 0; shard < narrowWidthShardCount; shard += 1) {
  const routes = sortedDocumentRoutes.filter((_, index) => index % narrowWidthShardCount === shard);
  test(`reference tables remain readable at narrow widths with system and fallback fonts (${shard + 1}/${narrowWidthShardCount})`, async ({ page, isMobile }) => {
    test.skip(!isMobile, 'Narrow-width layout pass runs once under the mobile project');
    test.setTimeout(180_000);
    await page.setViewportSize({ width: 375, height: 667 });
    if (shard === 0) await guideRoutes(page);
    const checkTables = async (route: string, label: string) => {
      await assertNoPageOverflow(page);
      const clippedCommands = await page.locator('main :is(.language-sh, .language-powershell) pre').evaluateAll(
        (blocks) => blocks.filter((block) => block.scrollWidth > block.clientWidth + 1)
          .map((block) => block.textContent?.slice(0, 60)),
      );
      expect(clippedCommands, `${route} (${label})`).toEqual([]);
      const tables = await page.locator('main table').evaluateAll((elements) =>
        elements.map((element) => ({
          content: element.scrollWidth,
          visible: element.clientWidth,
          cells: [...element.querySelectorAll('th, td')].map((cell) => ({
            width: cell.getBoundingClientRect().width,
            fontSize: parseFloat(getComputedStyle(cell).fontSize),
          })),
        })),
      );
      for (const dimensions of tables) {
        expect(dimensions.visible, `${route} (${label})`).toBeLessThanOrEqual(375);
        expect(dimensions.content, `${route} (${label})`).toBeLessThanOrEqual(dimensions.visible + 1);
        for (const cell of dimensions.cells) {
          expect(cell.width, `${route} (${label})`).toBeGreaterThan(0);
          expect(cell.fontSize, `${route} (${label})`).toBeGreaterThanOrEqual(14);
        }
      }
    };
    for (const route of routes) {
      await page.goto(route);
      await checkTables(route, 'system');
      await page.addStyleTag({ content: ':root { --vp-font-family-base: Arial; --vp-font-family-mono: "Courier New"; }' });
      await checkTables(route, 'fallback');
    }
  });
}

test('native theme switch retains light and dark choices', async ({ page, isMobile }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  await page.goto('/');
  const heroWordmark = page.locator('.VPHome .VPHero .heading .name.clip');
  const logoColor = () => page.locator('.VPNavBarTitle img.logo').evaluate(async (img: HTMLImageElement) => {
    await img.decode();
    const context = document.createElement('canvas').getContext('2d')!;
    context.drawImage(img, 0, 0);
    // Sample the solid vertical stroke of the D at the SVG's intrinsic size.
    return [...context.getImageData(80, 25, 1, 1).data];
  });
  await expect(page.locator('html')).toHaveClass(/dark/);
  await expect.poll(logoColor).toEqual([226, 232, 255, 255]);
  await expect(heroWordmark).toHaveCSS('background-color', 'rgb(226, 232, 255)');
  await page.emulateMedia({ colorScheme: 'dark' });
  if (isMobile) await page.getByRole('button', { name: 'mobile navigation', exact: true }).click();
  const toggle = page.getByRole('switch').filter({ visible: true });
  await toggle.click();
  await expect(page.locator('html')).not.toHaveClass(/dark/);
  await expect.poll(logoColor).toEqual([26, 27, 38, 255]);
  await expect(heroWordmark).toHaveCSS('background-color', 'rgb(26, 27, 38)');
  await page.reload();
  await expect(page.locator('html')).not.toHaveClass(/dark/);
  await expect.poll(logoColor).toEqual([26, 27, 38, 255]);
  await expect(heroWordmark).toHaveCSS('background-color', 'rgb(26, 27, 38)');
  if (isMobile) await page.getByRole('button', { name: 'mobile navigation', exact: true }).click();
  await page.getByRole('switch').filter({ visible: true }).click();
  await expect(page.locator('html')).toHaveClass(/dark/);
  await expect.poll(logoColor).toEqual([226, 232, 255, 255]);
  await expect(heroWordmark).toHaveCSS('background-color', 'rgb(226, 232, 255)');
  await page.reload();
  await expect(page.locator('html')).toHaveClass(/dark/);
});

test('client navigation and theme changes rerender diagrams', async ({ page, isMobile }) => {
  test.setTimeout(180_000);
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('/quickstart');
  await page.locator('.vp-doc a[href$="/profiles-and-categories"]').first().click();
  const diagram = page.locator('.mermaid svg');
  await expect(diagram).toBeVisible({ timeout: 30_000 });
  const previous = await diagram.getAttribute('id');
  await toggleTheme(page, isMobile);
  await expect(diagram).toBeVisible({ timeout: 30_000 });
  await expect(diagram).not.toHaveAttribute('id', previous!);
  expect(errors).toEqual([]);
});

for (const { name } of documents.filter(({ source }) => /^```mermaid\s*$/m.test(source))) {
  const guide = name.replace(/\.md$/, '');
  test(`${guide} has readable, accessible diagrams in light and dark modes`, async ({ page, isMobile }) => {
    test.setTimeout(180_000);
    if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
    const errors: string[] = [];
    page.on('pageerror', (error) => errors.push(error.message));
    page.on('console', (message) => {
      if (message.type() === 'error') errors.push(message.text());
    });
    await page.addInitScript(() => localStorage.setItem('vitepress-theme-appearance', 'light'));
    await page.goto(`/${guide}`);
    await expect(page.locator('html')).not.toHaveClass(/dark/);
    const lightId = await assertDiagramReadable(page);

    await toggleTheme(page, isMobile);
    await expect(page.locator('html')).toHaveClass(/dark/);
    await expect(page.locator('.mermaid svg')).not.toHaveAttribute('id', lightId!);
    await assertDiagramReadable(page);
    expect(errors).toEqual([]);
  });
}

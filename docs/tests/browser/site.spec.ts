import { expect, test } from '@playwright/test';
import { assertNoPageOverflow, openSearch } from './helpers';

test('removed pages render the 404 heading', async ({ page }) => {
  await page.goto('/arch-package-recipes');
  await expect(page.getByRole('heading', { name: 'Page not found', exact: true })).toBeVisible();
});

test('guide footer navigation opens the linked page and returns to the original guide', async ({ page }) => {
  await page.goto('/quickstart');
  const next = page.locator('.VPDocFooter .next');
  const destination = await next.evaluate((link: HTMLAnchorElement) => link.href);
  await next.click();
  await expect(page).toHaveURL(destination);
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(0);
  await page.locator('.VPDocFooter .prev').click();
  await expect(page).toHaveURL('/quickstart');
});

test('the terminal illustration matches the CLI progress and action styling', async ({ page }) => {
  await page.goto('/assets/terminal-screenshot.svg');
  const rows = page.locator('g[class^="live-"], g.checking, g.updating');
  expect(await rows.count()).toBeGreaterThan(0);
  for (const row of await rows.all()) {
    const fills = await row.locator('text:first-child, text:first-child tspan').evaluateAll((elements) =>
      elements.map((element) => getComputedStyle(element).fill));
    expect(new Set(fills)).toEqual(new Set(['rgb(125, 207, 255)']));
    await expect(row.locator('text').last()).toHaveCSS('fill', 'rgb(126, 133, 161)');
  }
  await expect(page.locator('g.checking text').last()).toHaveText('Checking for CLI updates');
  await expect(page.locator('g.updating text').last()).toHaveText('Updating CLI to v2026.01.01-2');
  await expect(page.locator('.command')).toHaveText('dot');
  await expect(page.locator('.startup text')).toHaveText('Updating · desktop profile · Arch Linux');
  await expect(page.locator('g.live-sync text').last()).toHaveText('18 left · Repository');
  const rowY = async (selector: string) => page.locator(selector).first().evaluate((element) =>
    element.getBoundingClientRect().y);
  const headerY = await rowY('.startup text');
  const upgradedY = await rowY('.upgraded text');
  expect(upgradedY).toBeGreaterThan(headerY);
  expect(await rowY('.checking text')).toBe(upgradedY);
  expect(await rowY('.updating text')).toBe(upgradedY);
  expect(await rowY('.live-sync text')).toBe(await rowY('.synced text'));
  const counts = await page.locator('g[class^="live-"] text:last-child').allTextContents();
  for (const count of counts) {
    expect(count).toMatch(/^([1-9]\d| \d) left · \S/);
  }
  for (const task of ['links', 'completions', 'packages']) {
    const block = page.locator(`g.${task}`);
    await expect(block.locator('text').first()).not.toContainText('actions');
    if (task === 'packages') {
      await expect(block.locator('text').first()).toHaveText('✓ Packages · 3.4s');
      await expect(block.locator('text:first-child tspan').last()).toHaveCSS('fill', 'rgb(126, 133, 161)');
    }
    const actions = block.locator('text:not(:first-child)');
    for (const action of await actions.all()) {
      const text = await action.textContent();
      expect(text).toMatch(/^\S+ \S/);
      await expect(action).toHaveCSS('fill', 'rgb(192, 202, 245)');
      await expect(action.locator('tspan').first()).toHaveCSS('fill', 'rgb(125, 207, 255)');
      if (text?.includes(' → ')) {
        await expect(action.locator('tspan').nth(1)).toHaveCSS('fill', 'rgb(126, 133, 161)');
      }
    }
  }
});

test('the terminal illustration preserves the completed transcript with reduced motion', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/assets/terminal-screenshot.svg');
  for (const row of await page.locator('.transient, g[class^="live-"]').all()) {
    await expect(row).toBeHidden();
  }
  await expect(page.locator('.command')).toBeVisible();
  for (const name of ['upgraded', 'startup', 'synced', 'links', 'completions', 'packages', 'summary', 'prompt']) {
    await expect(page.locator(`g.${name}`)).toBeVisible();
  }
  await expect(page.locator('.upgraded tspan').first()).toHaveCSS('font-weight', '700');
  await expect(page.locator('.upgraded tspan').nth(1)).toHaveCSS('fill', 'rgb(126, 133, 161)');
  await expect(page.locator('.upgraded tspan').last()).toHaveText('v2026.01.01-2');
  await expect(page.locator('.upgraded tspan').last()).toHaveCSS('fill', 'rgb(192, 202, 245)');
  await expect(page.locator('.synced text')).toHaveText('Repository synced · reloading configuration');
  await expect(page.locator('.synced tspan').first()).toHaveCSS('font-weight', '700');
  await expect(page.locator('.synced tspan').last()).toHaveCSS('fill', 'rgb(126, 133, 161)');
  await expect(page.locator('.completions text').last()).toHaveText(/write +symlinks\/config\/zsh\/completions\/_dotfiles$/);
  for (const label of await page.locator('.startup text:first-child tspan:first-child, .links text:first-child tspan:nth-child(2), .completions text:first-child tspan:nth-child(2), .packages text:first-child tspan:nth-child(2)').all()) {
    await expect(label).toHaveCSS('font-weight', '700');
  }
  const rowY = async (selector: string) => page.locator(selector).first().evaluate((element) =>
    element.getBoundingClientRect().y);
  const headerY = await rowY('.startup text');
  const noticeY = await rowY('.upgraded text');
  const syncY = await rowY('.synced text');
  const taskY = await rowY('.links text');
  expect(noticeY - headerY).toBe(48);
  expect(syncY - noticeY).toBe(24);
  expect(taskY - syncY).toBe(48);
  await expect(page.locator('.summary text')).toHaveText('Tasks · 3 changed · 14 unchanged · 8.3s');
  await expect(page.locator('.summary tspan').first()).toHaveCSS('fill', 'rgb(126, 133, 161)');
  await expect(page.locator('.summary tspan').nth(1)).toHaveCSS('fill', 'rgb(158, 206, 106)');
  const clipped = await page.locator('svg').evaluate((svg) => {
    const bounds = svg.getBoundingClientRect();
    return [...svg.querySelectorAll('text')].filter((text) => {
      const box = text.getBoundingClientRect();
      return box.width > 0 && (box.left < bounds.left || box.top < bounds.top ||
        box.right > bounds.right || box.bottom > bounds.bottom);
    }).map((text) => text.textContent);
  });
  expect(clipped).toEqual([]);
});

test('inline code and fenced code blocks render visibly on reference pages', async ({ page }) => {
  await page.goto('/cli-reference');
  const inline = page.locator('main :not(pre) > code').first();
  await expect(inline).toBeVisible();
  await expect(inline).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
  await expect(page.locator('main pre').first()).toBeVisible();
});

for (const theme of ['light', 'dark'] as const) {
  test(`the fixed header covers the restored homepage scroll position in ${theme} mode`, async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 400 });
    await page.addInitScript((choice) => localStorage.setItem('vitepress-theme-appearance', choice), theme);
    await page.goto('/', { waitUntil: 'networkidle' });
    const heading = page.locator('.home-about h2');
    const bar = page.locator('.VPNavBar');
    const background = await page.locator('body').evaluate((body) => getComputedStyle(body).backgroundColor);
    await heading.evaluate((element) => element.scrollIntoView());
    await expect(bar).toHaveCSS('background-color', background);

    // Hold hydration until the browser restores the heading behind the fixed bar.
    let resume!: () => void;
    const scripts = new Promise<void>((resolve) => { resume = resolve; });
    await page.route(/\.js(?:\?|$)/, async (route) => {
      await scripts;
      await route.continue();
    });
    try {
      await page.reload({ waitUntil: 'commit' });
      await expect.poll(() => heading.evaluate((element) => element.getBoundingClientRect().top))
        .toBeLessThan(await bar.evaluate((element) => element.getBoundingClientRect().bottom));
      await expect(bar).toHaveCSS('background-color', background);
    } finally {
      resume();
      await page.unrouteAll({ behavior: 'wait' });
    }
    await page.waitForLoadState('networkidle');
    await expect(bar).toHaveCSS('background-color', background);
  });

  test(`guides render accessible safety callouts in ${theme} mode`, async ({ page }) => {
    await page.addInitScript((choice) => localStorage.setItem('vitepress-theme-appearance', choice), theme);
    for (const guide of ['package-management', 'package-recipes', 'ai-agents', 'quickstart', 'profiles-and-categories', 'private-overlays']) {
      await page.goto(`/${guide}`);
      await expect(page.locator('html')).toHaveClass(theme === 'dark' ? /dark/ : /^(?!.*dark)/);
      const warnings = page.locator('.custom-block.warning');
      await expect(warnings.first()).toBeVisible();
      for (const warning of await warnings.all()) {
        await expect(warning).toBeVisible();
        await expect(warning.locator('.custom-block-title')).not.toBeEmpty();
        await expect(warning.locator('p:not(.custom-block-title)').first()).not.toBeEmpty();
        const appearance = await warning.evaluate((element) => {
          const style = getComputedStyle(element);
          const heading = element.querySelector('.custom-block-title');
          if (!heading) throw new Error('The warning must have a title');
          return {
            background: style.backgroundColor,
            pageBackground: getComputedStyle(document.body).backgroundColor,
            padding: parseFloat(style.paddingInlineStart),
            titleWeight: getComputedStyle(heading).fontWeight,
          };
        });
        expect(appearance.background, guide).not.toBe('rgba(0, 0, 0, 0)');
        expect(appearance.background, guide).not.toBe(appearance.pageBackground);
        expect(appearance.padding, guide).toBeGreaterThanOrEqual(16);
        expect(Number(appearance.titleWeight), guide).toBeGreaterThanOrEqual(500);
      }
      await assertNoPageOverflow(page);
    }
  });
}

test('search opens the relevant section of the published guide', async ({ page }) => {
  await page.goto('/');
  await openSearch(page);
  await page.locator('#pagefind-search-input').fill('symlinks');
  const result = page.locator('.PagefindSearchBox a[href*="/symlinks"]').first();
  await expect(result).toBeVisible();
  await result.click();
  await expect(page).toHaveURL(/\/symlinks(?:#.*)?$/);
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Symlinks');
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
  await expect(page.locator('.VPSidebar a[href="/symlinks"]')).toHaveCount(1);
});

for (const command of ['Everyday commands', 'Commands', 'dot up', 'dot log']) {
  test(`search puts Everyday commands first for ${command}`, async ({ page }) => {
    await page.goto('/');
    await openSearch(page);
    await page.locator('#pagefind-search-input').fill(command);
    await expect(page.locator('.pf-group-title').first()).toHaveAttribute('href', '/everyday-commands');
  });
}

test('CLI reference searches lead to the relevant lookup from the guides', async ({ page }) => {
  await page.goto('/everyday-commands');
  for (const [query, route] of [
    ['environment variables', 'environment-variables'],
    ['which profile wins', 'profile-resolution'],
    ['overlay merge rules', 'overlay-resolution'],
    ['dot graph', 'task-discovery'],
    ['run locks', 'state-and-storage'],
  ]) {
    await openSearch(page);
    await page.locator('#pagefind-search-input').fill(query);
    const result = page.locator(`.pf-group-title[href="/${route}"]`);
    await expect(result, query).toBeVisible();
    await result.click();
    await expect(page).toHaveURL(`/${route}`);
    await expect(page.locator('.VPNavBarMenu a.active')).toHaveText('CLI reference');
  }
});

test('topic discovery uses reader terminology, page descriptions, and section filters', async ({ page }) => {
  await page.goto('/quickstart');
  for (const [query, route, title] of [
    ['tab completion', 'completions', 'Completions'],
    ['Copilot JSON', 'agent-settings', 'Agent settings'],
    ['AI agents', 'ai-agents', 'AI agents'],
    ['share skills across projects', 'ai-agents', 'AI agents'],
    ['HKEY_CURRENT_USER', 'registry', 'Registry'],
    ['retire desktop', 'profiles-and-categories', 'Profiles and categories'],
    ['borrow a Bash prompt', 'shells', 'Shells'],
    ['shell prompt', 'shells', 'Shells'],
    ['Alacritty colors', 'shells', 'Shells'],
    ['tmux shortcuts', 'shells', 'Shells'],
    ['restore the original file', 'manage-home-links', 'Manage home links'],
    ['which source manages a home link', 'path-lookup', 'Path lookup'],
    ['recover from a partial update', 'troubleshooting', 'Troubleshooting'],
    ['borrow a Git alias', 'git-config', 'Git config'],
    ['Git templates', 'security-and-trust', 'Security and trust'],
    ['Vim and Neovim', 'vim-and-neovim', 'Vim and Neovim'],
    ['first update', 'quickstart', 'Quickstart'],
    ['dry-run', 'previews-and-side-effects', 'Previews and side effects'],
    ['remove dotfiles', 'remove-or-move-dotfiles', 'Remove or move dotfiles'],
    ['update packages', 'package-management', 'Package management'],
    ['automatic file cleanup', 'security-and-trust', 'Security and trust'],
    ['task selectors', 'task-reference', 'Task catalog'],
    ['dot runs Graphviz', 'startup-problems', 'Startup problems'],
    ['private overlay', 'private-overlays', 'Private overlays'],
    ['manual pinning', 'design-decisions', 'Design decisions'],
  ]) {
    await openSearch(page);
    await page.locator('#pagefind-search-input').fill(query);
    const result = page.locator(`.PagefindSearchBox .result[href*="/${route}"]`).first();
    await expect(result, query).toBeVisible();
    const topGroups = await page.locator('.PagefindSearchBox .pf-group-title').evaluateAll(
      (links) => links.slice(0, 5).map((link) => link.getAttribute('href')),
    );
    expect(topGroups.some((href) => href?.includes(`/${route}`)), query).toBe(true);
    await result.click();
    await expect(page).toHaveURL(new RegExp(`/${route}(?:#.*)?$`));
    await expect(page.getByRole('heading', { level: 1 })).toHaveText(title);
  }

  await openSearch(page);
  await page.locator('#pagefind-search-input').fill('dry-run');
  await expect(page.locator('.PagefindSearchBox .pf-group').first()).toBeVisible();
  await page.locator('.PagefindSearchBox .pf-filter-pill', { hasText: 'Development' }).click();
  await expect(page.locator('.PagefindSearchBox .pf-section-badge').first()).toHaveText('Development');
  await page.locator('.PagefindSearchBox .pf-filter-pill', { hasText: 'All' }).click();

  await page.locator('#pagefind-search-input').fill('Page not found');
  await expect(page.locator('.PagefindSearchBox')).toBeVisible();
  await expect(page.locator('.PagefindSearchBox .result[href*="/404"]')).toHaveCount(0);
});

test('keyboard skip navigation and search dismissal preserve visible focus', async ({ page }) => {
  await page.goto('/quickstart');
  await page.keyboard.press('Tab');
  const skip = page.getByRole('link', { name: 'Skip to content', exact: true });
  await expect(skip).toBeFocused();
  await expect(skip).toBeInViewport();
  const skipAppearance = await skip.evaluate((element) => ({
    clipPath: getComputedStyle(element).clipPath,
    width: element.getBoundingClientRect().width,
  }));
  expect(skipAppearance.clipPath).toBe('none');
  expect(skipAppearance.width).toBeGreaterThan(40);
  await page.keyboard.press('Enter');
  await expect(page.locator('#VPContent')).toBeFocused();

  await page.goto('/quickstart');
  const search = page.getByRole('button', { name: 'Search', exact: true });
  for (let step = 0; step < 20 && !await search.evaluate((element) => element === document.activeElement); step++) {
    await page.keyboard.press('Tab');
  }
  await expect(search).toBeFocused();
  const focusAppearance = await search.evaluate((element) => {
    const style = getComputedStyle(element);
    return { outline: style.outlineStyle, width: parseFloat(style.outlineWidth) };
  });
  expect(focusAppearance.outline).not.toBe('none');
  expect(focusAppearance.width).toBeGreaterThanOrEqual(1);
  await page.keyboard.press('Enter');
  await expect(page.locator('#pagefind-search-input')).toBeFocused();
  await page.keyboard.type('symlinks');
  await expect(page.locator('.PagefindSearchBox .result').first()).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('.PagefindSearchBox')).toHaveCount(0);
  await expect(search).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.locator('#pagefind-search-input')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(search).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  const shortcutOrigin = page.locator('.VPNavBarTitle a');
  await expect(shortcutOrigin).toBeFocused();
  await page.keyboard.press('Control+k');
  await expect(page.locator('#pagefind-search-input')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(shortcutOrigin).toBeFocused();
});

for (const theme of ['light', 'dark'] as const) {
  test(`body, links, PowerShell, and warning text meet contrast requirements in ${theme} mode`, async ({ page }) => {
    await page.addInitScript((choice) => localStorage.setItem('vitepress-theme-appearance', choice), theme);
    for (const route of ['/', '/quickstart', '/package-management', '/private-overlays']) {
      await page.goto(route);
      if (route === '/quickstart') {
        await page.waitForLoadState('networkidle');
        await page.getByRole('group', { name: 'Command platform' }).first().getByText('Windows').click();
        await expect(page.locator('main .language-powershell').first()).toBeVisible();
      }
      const selector = route === '/'
        ? '.VPHero .tagline, .VPHero .actions .VPButton, .VPHome .vp-doc p, .site-footer, .site-footer a'
        : 'main p, main p a, main li a, main :not(pre) > code, main .custom-block-title, main .platform-commands label, main .language-powershell .line > span, .site-footer, .site-footer a';
      const measurements = await page.locator(selector).evaluateAll((elements) => {
        type Color = [number, number, number, number];
        function color(value: string): Color {
          const match = value.match(/^rgba?\((.+)\)$/);
          if (!match) throw new Error(`Unsupported computed color: ${value}`);
          const channels = match[1].split(/[, /]+/).map(Number);
          if (channels.length < 3 || channels.some((channel) => !Number.isFinite(channel))) {
            throw new Error(`Invalid computed color: ${value}`);
          }
          return [channels[0], channels[1], channels[2], channels[3] ?? 1];
        }
        function composite(foreground: Color, background: Color): Color {
          const alpha = foreground[3];
          return [
            foreground[0] * alpha + background[0] * (1 - alpha),
            foreground[1] * alpha + background[1] * (1 - alpha),
            foreground[2] * alpha + background[2] * (1 - alpha),
            1,
          ];
        }
        function luminance(value: Color) {
          const linear = value.slice(0, 3).map((channel) => {
            const normalized = channel / 255;
            return normalized <= 0.04045 ? normalized / 12.92 : ((normalized + 0.055) / 1.055) ** 2.4;
          });
          return linear[0] * 0.2126 + linear[1] * 0.7152 + linear[2] * 0.0722;
        }
        return elements.filter((element) => element.getClientRects().length && element.textContent?.trim())
          .map((element) => {
            const ancestors: Element[] = [];
            for (let current: Element | null = element; current; current = current.parentElement) ancestors.push(current);
            let background: Color = [255, 255, 255, 1];
            for (const ancestor of ancestors.reverse()) {
              background = composite(color(getComputedStyle(ancestor).backgroundColor), background);
            }
            const style = getComputedStyle(element);
            const foreground = composite(color(style.color), background);
            const light = luminance(foreground);
            const dark = luminance(background);
            const large = parseFloat(style.fontSize) >= 24 ||
              (parseFloat(style.fontSize) >= 18.66 && Number(style.fontWeight) >= 700);
            return {
              text: element.textContent!.trim().slice(0, 90),
              ratio: (Math.max(light, dark) + 0.05) / (Math.min(light, dark) + 0.05),
              minimum: large ? 3 : 4.5,
            };
          });
      });
      expect(measurements.length).toBeGreaterThan(0);
      for (const measurement of measurements) {
        expect(measurement.ratio, `${route}: ${measurement.text}`).toBeGreaterThanOrEqual(measurement.minimum);
      }
    }
  });
}

test('removed guides and repository-only docs do not publish routes', async ({ request }) => {
  for (const path of [
    '/USAGE', '/LOCAL-PACKAGES', '/TESTING-RECIPES',
    '/local-package-recipes', '/ai-agent-configuration',
    '/git-configuration', '/documentation-site', '/README', '/README.md',
    '/update-lifecycle',
    '/configuration-reference', '/agent-deployment-internals', '/agent-deployment-maintenance',
    '/configuration-files', '/arch-package-recipes',
    '/USAGE.html', '/documentation-site.html',
  ]) {
    expect((await request.get(path)).status()).toBe(404);
  }
});

test('a saved system theme follows operating-system appearance', async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem('vitepress-theme-appearance', 'auto'));
  await page.emulateMedia({ colorScheme: 'light' });
  await page.goto('/');
  await expect(page.locator('html')).not.toHaveClass(/dark/);
  await page.emulateMedia({ colorScheme: 'dark' });
  await expect(page.locator('html')).toHaveClass(/dark/);
});
